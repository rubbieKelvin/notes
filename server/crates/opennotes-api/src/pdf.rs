//! PDF export built with `printpdf` and `image`, supporting prose, canvases, uploaded images, and YouTube/link previews.
use crate::text;
use image::GenericImageView;
use printpdf::path::{PaintMode, WindingOrder};
use printpdf::{
    BuiltinFont, Color, ColorBits, ColorSpace, Image, ImageTransform, ImageXObject, Line, Mm,
    PdfDocument, PdfDocumentReference, PdfLayerIndex, PdfLayerReference, PdfPageIndex, Point,
    Polygon, Px, Rgb, IndirectFontRef,
};
use serde_json::Value;
use std::collections::HashMap;
use yrs::{
    Any, Doc, Map, MapRef, Out, ReadTxn, Text, Transact, Xml,
    types::text::YChange,
    types::xml::{XmlElementRef, XmlFragment, XmlOut},
};

const PAGE_W: f32 = 210.0; // A4 width in mm
const PAGE_H: f32 = 297.0; // A4 height in mm
const MARGIN_X: f32 = 19.0;
const MARGIN_TOP: f32 = 20.0;
const MARGIN_BOTTOM: f32 = 18.0;
const CONTENT_W: f32 = PAGE_W - MARGIN_X * 2.0;
const PT_TO_MM: f32 = 25.4 / 72.0;

/// Decoded RGB image ready for embedding into a PDF via `printpdf`.
#[derive(Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// Decodes PNG, JPEG, WebP, or GIF bytes into an RGB8 image (compositing alpha over white).
pub fn decode_image(bytes: &[u8]) -> Option<DecodedImage> {
    let dyn_img = image::load_from_memory(bytes).ok()?;
    let (width, height) = dyn_img.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let rgba = dyn_img.to_rgba8();
    let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
    for px in rgba.pixels() {
        let [r, g, b, a] = px.0;
        let a = a as u16;
        let inv = 255 - a;
        rgb.push(((r as u16 * a + 255 * inv) / 255) as u8);
        rgb.push(((g as u16 * a + 255 * inv) / 255) as u8);
        rgb.push(((b as u16 * a + 255 * inv) / 255) as u8);
    }
    Some(DecodedImage { width, height, rgb })
}

pub struct PdfAssetNeeds {
    pub file_ids: Vec<String>,
    pub image_urls: Vec<String>,
}

/// Derives a YouTube thumbnail JPEG URL from a YouTube watch/shorts/youtu.be URL.
pub fn youtube_thumbnail_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let id = if let Some(rest) = trimmed
        .strip_prefix("https://youtu.be/")
        .or_else(|| trimmed.strip_prefix("http://youtu.be/"))
    {
        rest.split(['?', '&', '#', '/']).next()
    } else if trimmed.contains("youtube.com") || trimmed.contains("youtube-nocookie.com") {
        if let Some(after) = trimmed.split("/shorts/").nth(1) {
            after.split(['?', '&', '#', '/']).next()
        } else if let Some(after) = trimmed.split("/embed/").nth(1) {
            after.split(['?', '&', '#', '/']).next()
        } else if let Some(q) = trimmed.split('?').nth(1) {
            q.split('&')
                .find_map(|p| p.strip_prefix("v="))
                .and_then(|v| v.split(['#', '/']).next())
        } else {
            None
        }
    } else {
        None
    }?;
    let valid = !id.is_empty()
        && id.len() <= 20
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    valid.then(|| format!("https://img.youtube.com/vi/{id}/hqdefault.jpg"))
}

/// Collects all file IDs (from `fileBlock` & canvas `image` shapes) and image URLs (from `linkCard` & `clip`).
pub fn collect_asset_needs(doc: &Doc) -> PdfAssetNeeds {
    let mut file_ids = Vec::new();
    let mut image_urls = Vec::new();
    for id in text::file_ids(doc) {
        file_ids.push(id.to_string());
    }
    let tabs = text::tabs(doc);
    let txn = doc.transact();
    for (_, frag) in &tabs {
        for child in frag.children(&txn) {
            collect_urls(&txn, child, &mut image_urls);
        }
    }
    image_urls.sort();
    image_urls.dedup();
    PdfAssetNeeds { file_ids, image_urls }
}

fn collect_urls<T: ReadTxn>(txn: &T, n: XmlOut, urls: &mut Vec<String>) {
    let XmlOut::Element(e) = n else { return };
    let attr = |k: &str| match e.get_attribute(txn, k) {
        Some(Out::Any(Any::String(s))) => s.to_string(),
        _ => String::new(),
    };
    match e.tag().as_ref() {
        "linkCard" => {
            let img = attr("image");
            if img.starts_with("https://") || img.starts_with("http://") {
                urls.push(img);
            } else if let Some(yt) = youtube_thumbnail_url(&attr("url")) {
                urls.push(yt);
            }
        }
        "clip" => {
            if let Some(yt) = youtube_thumbnail_url(&attr("url")) {
                urls.push(yt);
            }
        }
        _ => {
            for c in e.children(txn) {
                collect_urls(txn, c, urls);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum FontKind {
    Regular,
    Bold,
    Mono,
}

impl FontKind {
    fn avg_char_mm(self, size_pt: f32) -> f32 {
        let factor = match self {
            FontKind::Regular => 0.49,
            FontKind::Bold => 0.53,
            FontKind::Mono => 0.60,
        };
        size_pt * factor * PT_TO_MM
    }
}

struct PdfWriter {
    doc: PdfDocumentReference,
    pages: Vec<(PdfPageIndex, PdfLayerIndex)>,
    cur_layer: PdfLayerReference,
    y: f32,
    f_regular: IndirectFontRef,
    f_bold: IndirectFontRef,
    f_mono: IndirectFontRef,
}

impl PdfWriter {
    fn new(title: &str) -> Self {
        let (doc, p1, l1) = PdfDocument::new(title, Mm(PAGE_W), Mm(PAGE_H), "Layer 1");
        let f_regular = doc.add_builtin_font(BuiltinFont::Helvetica).unwrap();
        let f_bold = doc.add_builtin_font(BuiltinFont::HelveticaBold).unwrap();
        let f_mono = doc.add_builtin_font(BuiltinFont::Courier).unwrap();
        let cur_layer = doc.get_page(p1).get_layer(l1);
        Self {
            doc,
            pages: vec![(p1, l1)],
            cur_layer,
            y: PAGE_H - MARGIN_TOP,
            f_regular,
            f_bold,
            f_mono,
        }
    }

    fn font(&self, kind: FontKind) -> &IndirectFontRef {
        match kind {
            FontKind::Regular => &self.f_regular,
            FontKind::Bold => &self.f_bold,
            FontKind::Mono => &self.f_mono,
        }
    }

    fn new_page(&mut self) {
        let (p, l) = self.doc.add_page(Mm(PAGE_W), Mm(PAGE_H), "Layer 1");
        self.pages.push((p, l));
        self.cur_layer = self.doc.get_page(p).get_layer(l);
        self.y = PAGE_H - MARGIN_TOP;
    }

    fn ensure_space(&mut self, needed_mm: f32) {
        if self.y - needed_mm < MARGIN_BOTTOM {
            self.new_page();
        }
    }

    fn draw_line(&mut self, x: f32, text: &str, kind: FontKind, size_pt: f32, leading_mm: f32, rgb: (f32, f32, f32)) {
        self.ensure_space(leading_mm);
        self.cur_layer.set_fill_color(Color::Rgb(Rgb::new(rgb.0, rgb.1, rgb.2, None)));
        self.cur_layer.use_text(sanitize_winansi(text), size_pt, Mm(x), Mm(self.y), self.font(kind));
        self.y -= leading_mm;
    }

    fn draw_text_at(&self, x: f32, y: f32, text: &str, kind: FontKind, size_pt: f32, rgb: (f32, f32, f32)) {
        self.cur_layer.set_fill_color(Color::Rgb(Rgb::new(rgb.0, rgb.1, rgb.2, None)));
        self.cur_layer.use_text(sanitize_winansi(text), size_pt, Mm(x), Mm(y), self.font(kind));
    }

    fn draw_rule(&self, y: f32, x1: f32, x2: f32, thickness_pt: f32, rgb: (f32, f32, f32)) {
        self.cur_layer.set_outline_color(Color::Rgb(Rgb::new(rgb.0, rgb.1, rgb.2, None)));
        self.cur_layer.set_outline_thickness(thickness_pt);
        self.cur_layer.add_line(Line {
            points: vec![
                (Point::new(Mm(x1), Mm(y)), false),
                (Point::new(Mm(x2), Mm(y)), false),
            ],
            is_closed: false,
        });
    }

    fn draw_rect(&self, x: f32, y_bottom: f32, w: f32, h: f32, fill: Option<(f32, f32, f32)>, stroke: Option<(f32, (f32, f32, f32))>) {
        let mode = match (fill, stroke) {
            (Some(f), Some((lw, s))) => {
                self.cur_layer.set_fill_color(Color::Rgb(Rgb::new(f.0, f.1, f.2, None)));
                self.cur_layer.set_outline_color(Color::Rgb(Rgb::new(s.0, s.1, s.2, None)));
                self.cur_layer.set_outline_thickness(lw);
                PaintMode::FillStroke
            }
            (Some(f), None) => {
                self.cur_layer.set_fill_color(Color::Rgb(Rgb::new(f.0, f.1, f.2, None)));
                PaintMode::Fill
            }
            (None, Some((lw, s))) => {
                self.cur_layer.set_outline_color(Color::Rgb(Rgb::new(s.0, s.1, s.2, None)));
                self.cur_layer.set_outline_thickness(lw);
                PaintMode::Stroke
            }
            (None, None) => return,
        };
        self.cur_layer.add_polygon(Polygon {
            rings: vec![vec![
                (Point::new(Mm(x), Mm(y_bottom)), false),
                (Point::new(Mm(x + w), Mm(y_bottom)), false),
                (Point::new(Mm(x + w), Mm(y_bottom + h)), false),
                (Point::new(Mm(x), Mm(y_bottom + h)), false),
            ]],
            mode,
            winding_order: WindingOrder::NonZero,
        });
    }

    fn draw_image(&self, img: &DecodedImage, x: f32, y_bottom: f32, w_mm: f32, h_mm: f32) {
        let xobj = ImageXObject {
            width: Px(img.width as usize),
            height: Px(img.height as usize),
            color_space: ColorSpace::Rgb,
            bits_per_component: ColorBits::Bit8,
            interpolate: true,
            image_data: img.rgb.clone(),
            image_filter: None,
            clipping_bbox: None,
            smask: None,
        };
        let pdf_img = Image::from(xobj);
        let native_w_mm = (img.width as f32 / 300.0) * 25.4;
        let native_h_mm = (img.height as f32 / 300.0) * 25.4;
        pdf_img.add_to_layer(
            self.cur_layer.clone(),
            ImageTransform {
                translate_x: Some(Mm(x)),
                translate_y: Some(Mm(y_bottom)),
                scale_x: Some(w_mm / native_w_mm.max(0.01)),
                scale_y: Some(h_mm / native_h_mm.max(0.01)),
                dpi: Some(300.0),
                ..Default::default()
            },
        );
    }

    fn write_wrapped(&mut self, x: f32, max_w: f32, text: &str, kind: FontKind, size_pt: f32, leading_mm: f32, rgb: (f32, f32, f32)) {
        for line in wrap_text(text, max_w, kind, size_pt) {
            self.draw_line(x, &line, kind, size_pt, leading_mm, rgb);
        }
    }

    fn finish(self) -> Vec<u8> {
        let total = self.pages.len();
        for (idx, (p, l)) in self.pages.iter().enumerate() {
            let layer = self.doc.get_page(*p).get_layer(*l);
            layer.set_fill_color(Color::Rgb(Rgb::new(0.45, 0.45, 0.44, None)));
            layer.use_text(
                format!("Page {} of {}", idx + 1, total),
                8.5,
                Mm(MARGIN_X),
                Mm(10.0),
                &self.f_regular,
            );
        }
        self.doc.save_to_bytes().unwrap_or_default()
    }
}

/// Renders a `yrs::Doc` into a PDF without external assets (used in tests).
#[allow(dead_code)]
pub fn render(doc: &Doc) -> Vec<u8> {
    render_with_assets(doc, &HashMap::new())
}

/// Renders a `yrs::Doc` into a multi-page A4 PDF using `printpdf`, embedding canvases, images, and link previews.
pub fn render_with_assets(doc: &Doc, assets: &HashMap<String, DecodedImage>) -> Vec<u8> {
    let title = text::meta(doc, "title");
    let doc_title = if title.is_empty() { "Untitled" } else { &title };
    let mut pdf = PdfWriter::new(doc_title);
    let ink = (0.09, 0.09, 0.09);

    if !title.is_empty() {
        pdf.write_wrapped(MARGIN_X, CONTENT_W, &title, FontKind::Bold, 20.0, 8.8, ink);
        pdf.draw_rule(pdf.y + 1.5, MARGIN_X, PAGE_W - MARGIN_X, 0.75, (0.88, 0.88, 0.87));
        pdf.y -= 3.5;
    }

    let tabs = text::tabs(doc);
    let canvases = doc.get_or_insert_map("canvases");
    let txn = doc.transact();
    for (name, frag) in &tabs {
        if tabs.len() > 1 {
            pdf.y -= 2.0;
            let label = if name.trim().is_empty() { "Untitled" } else { name.trim() };
            pdf.write_wrapped(MARGIN_X, CONTENT_W, label, FontKind::Bold, 14.5, 6.6, ink);
            pdf.y -= 1.0;
        }
        for child in frag.children(&txn) {
            render_node(&txn, &canvases, child, assets, &mut pdf);
        }
    }

    pdf.finish()
}

fn attr_str<T: ReadTxn>(txn: &T, e: &XmlElementRef, key: &str) -> String {
    match e.get_attribute(txn, key) {
        Some(Out::Any(Any::String(s))) => s.to_string(),
        Some(Out::Any(a)) => {
            let mut buf = String::new();
            a.to_json(&mut buf);
            serde_json::from_str::<Value>(&buf)
                .ok()
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_default()
        }
        _ => String::new(),
    }
}

fn plain_text<T: ReadTxn>(txn: &T, n: XmlOut, out: &mut String) {
    match n {
        XmlOut::Text(t) => {
            for d in t.diff(txn, YChange::identity) {
                if let Out::Any(Any::String(s)) = &d.insert {
                    out.push_str(s);
                }
            }
        }
        XmlOut::Fragment(f) => f.children(txn).for_each(|c| plain_text(txn, c, out)),
        XmlOut::Element(e) => match e.tag().as_ref() {
            "inlineMath" => out.push_str(&format!("${}$", attr_str(txn, &e, "latex"))),
            "hardBreak" => out.push('\n'),
            "noteRef" => out.push_str(&format!("[[{}]]", attr_str(txn, &e, "title"))),
            _ => e.children(txn).for_each(|c| plain_text(txn, c, out)),
        },
    }
}

fn render_node<T: ReadTxn>(
    txn: &T,
    canvases: &MapRef,
    n: XmlOut,
    assets: &HashMap<String, DecodedImage>,
    pdf: &mut PdfWriter,
) {
    let ink = (0.09, 0.09, 0.09);
    let muted = (0.38, 0.38, 0.37);
    let XmlOut::Element(e) = n else { return };

    match e.tag().as_ref() {
        "heading" => {
            let level = match e.get_attribute(txn, "level") {
                Some(Out::Any(Any::Number(yrs::Number::Float(v)))) => v as usize,
                Some(Out::Any(Any::Number(yrs::Number::Int(v)))) => v as usize,
                _ => 1,
            };
            let mut inner = String::new();
            e.children(txn).for_each(|c| plain_text(txn, c, &mut inner));
            if !inner.trim().is_empty() {
                let (size, leading, gap) = match level {
                    1 => (18.0, 8.0, 3.0),
                    2 => (14.5, 6.6, 2.5),
                    _ => (12.0, 5.6, 2.0),
                };
                pdf.y -= gap;
                pdf.write_wrapped(MARGIN_X, CONTENT_W, inner.trim(), FontKind::Bold, size, leading, ink);
                pdf.y -= 1.0;
            }
        }
        "paragraph" => {
            let mut inner = String::new();
            e.children(txn).for_each(|c| plain_text(txn, c, &mut inner));
            if inner.trim().is_empty() {
                pdf.y -= 2.0;
            } else {
                pdf.write_wrapped(MARGIN_X, CONTENT_W, inner.trim(), FontKind::Regular, 10.5, 5.2, ink);
                pdf.y -= 1.5;
            }
        }
        "horizontalRule" => {
            pdf.ensure_space(6.0);
            pdf.draw_rule(pdf.y + 1.5, MARGIN_X, PAGE_W - MARGIN_X, 0.6, (0.85, 0.85, 0.84));
            pdf.y -= 4.5;
        }
        "blockMath" => {
            let latex = attr_str(txn, &e, "latex");
            if !latex.trim().is_empty() {
                pdf.y -= 1.5;
                pdf.write_wrapped(MARGIN_X + 8.0, CONTENT_W - 16.0, &format!("$$ {} $$", latex.trim()), FontKind::Mono, 10.0, 5.2, ink);
                pdf.y -= 1.5;
            }
        }
        "codeBlock" | "mermaid" | "runbook" => {
            let mut code = String::new();
            e.children(txn).for_each(|c| plain_text(txn, c, &mut code));
            let mut code_lines = Vec::new();
            for line in code.lines() {
                code_lines.extend(wrap_text(line, CONTENT_W - 6.0, FontKind::Mono, 9.0));
            }
            if !code_lines.is_empty() {
                let leading = 4.5;
                let block_h = code_lines.len() as f32 * leading + 4.0;
                pdf.ensure_space(block_h.min(42.0));
                let start_y = pdf.y + 3.0;
                let box_h = (code_lines.len() as f32 * leading + 3.5).min(start_y - MARGIN_BOTTOM);
                pdf.draw_rect(MARGIN_X, start_y - box_h, CONTENT_W, box_h, Some((0.96, 0.96, 0.95)), None);
                for cl in code_lines {
                    pdf.draw_line(MARGIN_X + 3.0, &cl, FontKind::Mono, 9.0, leading, ink);
                }
                pdf.y -= 3.0;
            }
        }
        "blockquote" | "callout" | "aiSource" => {
            let mut inner = String::new();
            e.children(txn).for_each(|c| plain_text(txn, c, &mut inner));
            if !inner.trim().is_empty() {
                let start_y = pdf.y + 3.0;
                pdf.write_wrapped(MARGIN_X + 4.5, CONTENT_W - 5.0, inner.trim(), FontKind::Regular, 10.5, 5.2, muted);
                let end_y = pdf.y + 1.5;
                if start_y > end_y {
                    pdf.cur_layer.set_outline_color(Color::Rgb(Rgb::new(0.80, 0.80, 0.78, None)));
                    pdf.cur_layer.set_outline_thickness(2.0);
                    pdf.cur_layer.add_line(Line {
                        points: vec![
                            (Point::new(Mm(MARGIN_X + 1.0), Mm(start_y)), false),
                            (Point::new(Mm(MARGIN_X + 1.0), Mm(end_y)), false),
                        ],
                        is_closed: false,
                    });
                }
                pdf.y -= 1.5;
            }
        }
        "bulletList" | "orderedList" | "taskList" => {
            let ordered = e.tag().as_ref() == "orderedList";
            for (idx, child) in e.children(txn).enumerate() {
                let XmlOut::Element(li) = child else { continue };
                let mut inner = String::new();
                li.children(txn).for_each(|c| plain_text(txn, c, &mut inner));
                let bullet = if ordered {
                    format!("{}.", idx + 1)
                } else {
                    match li.get_attribute(txn, "checked") {
                        Some(Out::Any(Any::Bool(true))) => "[x]".to_string(),
                        Some(Out::Any(Any::Bool(false))) => "[ ]".to_string(),
                        _ => "*".to_string(),
                    }
                };
                let wrapped = wrap_text(inner.trim(), CONTENT_W - 7.0, FontKind::Regular, 10.5);
                for (widx, wline) in wrapped.into_iter().enumerate() {
                    if widx == 0 {
                        pdf.ensure_space(5.2);
                        let y_before = pdf.y;
                        pdf.draw_line(MARGIN_X + 0.5, &bullet, FontKind::Regular, 10.5, 5.2, muted);
                        pdf.y = y_before;
                    }
                    pdf.draw_line(MARGIN_X + 7.0, &wline, FontKind::Regular, 10.5, 5.2, ink);
                }
            }
            pdf.y -= 1.5;
        }
        "fileBlock" => {
            let file_id = attr_str(txn, &e, "fileId");
            let name = attr_str(txn, &e, "name");
            let mime = attr_str(txn, &e, "mime");
            if let Some(img) = assets.get(&file_id) {
                render_embedded_image(img, if name.is_empty() { None } else { Some(&name) }, pdf);
            } else if !file_id.is_empty() {
                pdf.write_wrapped(MARGIN_X, CONTENT_W, &format!("[File \"{name}\" ({mime})]"), FontKind::Regular, 10.0, 5.0, muted);
                pdf.y -= 1.5;
            }
        }
        "linkCard" => {
            let url = attr_str(txn, &e, "url");
            let title = attr_str(txn, &e, "title");
            let image_attr = attr_str(txn, &e, "image");
            let img = assets
                .get(&image_attr)
                .or_else(|| youtube_thumbnail_url(&url).and_then(|u| assets.get(&u)));
            render_link_card(img, &title, &url, pdf);
        }
        "clip" => {
            let url = attr_str(txn, &e, "url");
            let mut inner = String::new();
            e.children(txn).for_each(|c| plain_text(txn, c, &mut inner));
            let img = youtube_thumbnail_url(&url).and_then(|u| assets.get(&u));
            render_link_card(img, inner.trim(), &url, pdf);
        }
        "canvasBlock" => {
            let cid = attr_str(txn, &e, "canvasId");
            let ctitle = attr_str(txn, &e, "title");
            render_canvas(txn, canvases, &cid, &ctitle, assets, pdf);
        }
        "table" => {
            for row in e.children(txn) {
                let XmlOut::Element(tr) = row else { continue };
                let mut cells = Vec::new();
                for cell in tr.children(txn) {
                    let XmlOut::Element(td) = cell else { continue };
                    let mut inner = String::new();
                    td.children(txn).for_each(|c| plain_text(txn, c, &mut inner));
                    cells.push(inner.trim().replace('\n', " "));
                }
                if !cells.is_empty() {
                    pdf.write_wrapped(MARGIN_X, CONTENT_W, &cells.join("  |  "), FontKind::Regular, 9.5, 4.8, ink);
                }
            }
            pdf.y -= 2.0;
        }
        _ => {
            e.children(txn).for_each(|c| render_node(txn, canvases, c, assets, pdf));
        }
    }
}

fn render_embedded_image(img: &DecodedImage, caption: Option<&str>, pdf: &mut PdfWriter) {
    let max_h = 110.0;
    let aspect = (img.height as f32) / (img.width.max(1) as f32);
    let mut draw_w = CONTENT_W.min(img.width as f32 * PT_TO_MM * 0.75);
    let mut draw_h = draw_w * aspect;
    if draw_h > max_h {
        draw_h = max_h;
        draw_w = draw_h / aspect.max(0.01);
    }
    let extra = if caption.is_some() { 7.0 } else { 3.0 };
    pdf.ensure_space(draw_h + extra);
    let y_bottom = pdf.y - draw_h;
    pdf.draw_image(img, MARGIN_X, y_bottom, draw_w, draw_h);
    pdf.y = y_bottom - 2.5;
    if let Some(cap) = caption {
        pdf.draw_line(MARGIN_X, cap, FontKind::Regular, 8.5, 4.2, (0.45, 0.45, 0.44));
    }
    pdf.y -= 2.0;
}

fn render_link_card(img: Option<&DecodedImage>, title: &str, url: &str, pdf: &mut PdfWriter) {
    let thumb_h = if img.is_some() { 46.0 } else { 0.0 };
    let text_h = 12.5;
    let total_h = thumb_h + text_h;
    pdf.ensure_space(total_h + 4.0);
    let top_y = pdf.y;
    let box_y = top_y - total_h;
    pdf.draw_rect(MARGIN_X, box_y, CONTENT_W, total_h, Some((0.98, 0.98, 0.97)), Some((0.6, (0.85, 0.85, 0.84))));
    if let Some(im) = img {
        let aspect = (im.height as f32) / (im.width.max(1) as f32);
        let draw_h = thumb_h;
        let draw_w = (draw_h / aspect.max(0.01)).min(CONTENT_W);
        let x_off = MARGIN_X + (CONTENT_W - draw_w) / 2.0;
        pdf.draw_image(im, x_off, top_y - draw_h, draw_w, draw_h);
    }
    let label = if title.trim().is_empty() { url } else { title.trim() };
    let label_short: String = label.chars().take(72).collect();
    let url_short: String = url.chars().take(80).collect();
    pdf.draw_text_at(MARGIN_X + 3.5, box_y + 7.0, &label_short, FontKind::Bold, 9.5, (0.09, 0.09, 0.09));
    pdf.draw_text_at(MARGIN_X + 3.5, box_y + 2.5, &url_short, FontKind::Regular, 8.0, (0.38, 0.38, 0.37));
    pdf.y = box_y - 3.5;
}

fn num(v: &Value, default: f32) -> f32 {
    v.as_f64().map(|n| n as f32).unwrap_or(default)
}

fn hex_rgb(hex: &str) -> (f32, f32, f32) {
    let h = hex.trim().strip_prefix('#').unwrap_or("");
    if h.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        ) {
            return (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
        }
    }
    (0.09, 0.09, 0.09)
}

fn render_canvas<T: ReadTxn>(
    txn: &T,
    canvases: &MapRef,
    canvas_id: &str,
    title: &str,
    assets: &HashMap<String, DecodedImage>,
    pdf: &mut PdfWriter,
) {
    let Some(Out::YMap(shapes_map)) = canvases.get(txn, canvas_id) else {
        return;
    };
    let mut shapes: Vec<Value> = shapes_map
        .iter(txn)
        .filter_map(|(_, v)| match v {
            Out::YMap(m) => {
                let mut obj = serde_json::Map::new();
                for (k, val) in m.iter(txn) {
                    if let Out::Any(a) = val {
                        let mut buf = String::new();
                        a.to_json(&mut buf);
                        if let Ok(jv) = serde_json::from_str::<Value>(&buf) {
                            obj.insert(k.to_string(), jv);
                        }
                    }
                }
                Some(Value::Object(obj))
            }
            _ => None,
        })
        .collect();
    if shapes.is_empty() {
        return;
    }
    shapes.sort_by(|a, b| num(&a["index"], 0.0).total_cmp(&num(&b["index"], 0.0)));

    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for s in &shapes {
        let (x, y) = (num(&s["x"], 0.0), num(&s["y"], 0.0));
        let (w, h) = (num(&s["w"], 80.0).abs(), num(&s["h"], 30.0).abs());
        match s["type"].as_str().unwrap_or("") {
            "line" | "arrow" => {
                let (x1, y1) = (num(&s["start"]["x"], x), num(&s["start"]["y"], y));
                let (x2, y2) = (num(&s["end"]["x"], x), num(&s["end"]["y"], y));
                min_x = min_x.min(x1).min(x2);
                min_y = min_y.min(y1).min(y2);
                max_x = max_x.max(x1).max(x2);
                max_y = max_y.max(y1).max(y2);
            }
            "draw" => {
                if let Some(pts) = s["points"].as_array() {
                    for chunk in pts.chunks(3) {
                        if chunk.len() >= 2 {
                            let px = x + num(&chunk[0], 0.0);
                            let py = y + num(&chunk[1], 0.0);
                            min_x = min_x.min(px);
                            min_y = min_y.min(py);
                            max_x = max_x.max(px);
                            max_y = max_y.max(py);
                        }
                    }
                }
            }
            _ => {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + w);
                max_y = max_y.max(y + h);
            }
        }
    }
    if !min_x.is_finite() {
        return;
    }

    let bw = (max_x - min_x).max(1.0);
    let bh = (max_y - min_y).max(1.0);
    let pad = 6.0;
    let max_box_h = 92.0;
    let scale = ((CONTENT_W - pad * 2.0) / bw)
        .min((max_box_h - pad * 2.0) / bh)
        .min(0.55);
    let box_h = (bh * scale + pad * 2.0).max(28.0);

    if !title.trim().is_empty() {
        pdf.ensure_space(box_h + 8.0);
        pdf.draw_line(MARGIN_X, title.trim(), FontKind::Bold, 10.0, 5.0, (0.38, 0.38, 0.37));
    } else {
        pdf.ensure_space(box_h + 4.0);
    }

    let box_top = pdf.y;
    let box_bottom = box_top - box_h;
    pdf.draw_rect(MARGIN_X, box_bottom, CONTENT_W, box_h, Some((0.98, 0.98, 0.97)), Some((0.6, (0.85, 0.85, 0.84))));

    let offset_x = MARGIN_X + (CONTENT_W - bw * scale) / 2.0 - min_x * scale;
    let map_x = |cx: f32| offset_x + cx * scale;
    let map_y = |cy: f32| box_top - pad - (cy - min_y) * scale;

    for s in &shapes {
        let t = s["type"].as_str().unwrap_or("");
        let (x, y) = (num(&s["x"], 0.0), num(&s["y"], 0.0));
        let (w, h) = (num(&s["w"], 80.0), num(&s["h"], 30.0));
        let rgb = hex_rgb(s["color"].as_str().unwrap_or("#171717"));
        let sw = (num(&s["size"], 2.0) * scale / PT_TO_MM).clamp(0.6, 4.0);
        let filled = s["fill"].as_bool().unwrap_or(false);

        match t {
            "rect" => {
                let fill = filled.then_some((rgb.0 * 0.2 + 0.8, rgb.1 * 0.2 + 0.8, rgb.2 * 0.2 + 0.8));
                pdf.draw_rect(map_x(x), map_y(y + h), w * scale, h * scale, fill, Some((sw, rgb)));
            }
            "frame" => {
                pdf.draw_rect(
                    map_x(x),
                    map_y(y + h),
                    w * scale,
                    h * scale,
                    Some((0.96, 0.96, 0.95)),
                    Some((0.8, (0.66, 0.64, 0.62))),
                );
            }
            "ellipse" => {
                let cx = map_x(x + w / 2.0);
                let cy = map_y(y + h / 2.0);
                let rx = (w * scale / 2.0).abs();
                let ry = (h * scale / 2.0).abs();
                let pts: Vec<(Point, bool)> = (0..24)
                    .map(|i| {
                        let a = (i as f32) * std::f32::consts::TAU / 24.0;
                        (Point::new(Mm(cx + rx * a.cos()), Mm(cy + ry * a.sin())), false)
                    })
                    .collect();
                let mode = if filled {
                    let soft = (rgb.0 * 0.2 + 0.8, rgb.1 * 0.2 + 0.8, rgb.2 * 0.2 + 0.8);
                    pdf.cur_layer.set_fill_color(Color::Rgb(Rgb::new(soft.0, soft.1, soft.2, None)));
                    PaintMode::FillStroke
                } else {
                    PaintMode::Stroke
                };
                pdf.cur_layer.set_outline_color(Color::Rgb(Rgb::new(rgb.0, rgb.1, rgb.2, None)));
                pdf.cur_layer.set_outline_thickness(sw);
                pdf.cur_layer.add_polygon(Polygon {
                    rings: vec![pts],
                    mode,
                    winding_order: WindingOrder::NonZero,
                });
            }
            "line" | "arrow" => {
                let (x1, y1) = (map_x(num(&s["start"]["x"], x)), map_y(num(&s["start"]["y"], y)));
                let (x2, y2) = (map_x(num(&s["end"]["x"], x)), map_y(num(&s["end"]["y"], y)));
                pdf.cur_layer.set_outline_color(Color::Rgb(Rgb::new(rgb.0, rgb.1, rgb.2, None)));
                pdf.cur_layer.set_outline_thickness(sw);
                pdf.cur_layer.add_line(Line {
                    points: vec![
                        (Point::new(Mm(x1), Mm(y1)), false),
                        (Point::new(Mm(x2), Mm(y2)), false),
                    ],
                    is_closed: false,
                });
                if t == "arrow" {
                    let dx = x2 - x1;
                    let dy = y2 - y1;
                    let len = (dx * dx + dy * dy).sqrt().max(0.1);
                    let (ux, uy) = (dx / len, dy / len);
                    let head = 2.5;
                    pdf.cur_layer.set_fill_color(Color::Rgb(Rgb::new(rgb.0, rgb.1, rgb.2, None)));
                    pdf.cur_layer.add_polygon(Polygon {
                        rings: vec![vec![
                            (Point::new(Mm(x2), Mm(y2)), false),
                            (Point::new(Mm(x2 - ux * head + uy * 1.2), Mm(y2 - uy * head - ux * 1.2)), false),
                            (Point::new(Mm(x2 - ux * head - uy * 1.2), Mm(y2 - uy * head + ux * 1.2)), false),
                        ]],
                        mode: PaintMode::Fill,
                        winding_order: WindingOrder::NonZero,
                    });
                }
            }
            "draw" => {
                if let Some(pts) = s["points"].as_array() {
                    let line_pts: Vec<(Point, bool)> = pts
                        .chunks(3)
                        .filter(|c| c.len() >= 2)
                        .map(|c| {
                            (
                                Point::new(Mm(map_x(x + num(&c[0], 0.0))), Mm(map_y(y + num(&c[1], 0.0)))),
                                false,
                            )
                        })
                        .collect();
                    if line_pts.len() >= 2 {
                        pdf.cur_layer.set_outline_color(Color::Rgb(Rgb::new(rgb.0, rgb.1, rgb.2, None)));
                        pdf.cur_layer.set_outline_thickness(sw);
                        pdf.cur_layer.add_line(Line { points: line_pts, is_closed: false });
                    }
                }
            }
            "image" => {
                let src = s["src"].as_str().unwrap_or("");
                let id = src
                    .strip_prefix("/v1/files/")
                    .or_else(|| src.strip_prefix("/v1/assets/"))
                    .unwrap_or("");
                if let Some(im) = assets.get(id) {
                    pdf.draw_image(im, map_x(x), map_y(y + h), w * scale, h * scale);
                }
            }
            "text" | "note" | "math" => {
                let txt = if t == "math" {
                    format!("${}$", s["latex"].as_str().unwrap_or(""))
                } else {
                    s["text"].as_str().unwrap_or("").to_string()
                };
                if t == "note" {
                    pdf.draw_rect(
                        map_x(x),
                        map_y(y + h),
                        w * scale,
                        h * scale,
                        Some((0.996, 0.941, 0.541)),
                        Some((0.6, (0.918, 0.702, 0.031))),
                    );
                }
                if !txt.trim().is_empty() {
                    let fs = (num(&s["fontSize"], if t == "note" { 13.0 } else { 16.0 }) * scale / PT_TO_MM).clamp(7.0, 18.0);
                    let line: String = txt.lines().next().unwrap_or("").chars().take(48).collect();
                    let tx = if t == "note" { map_x(x + 8.0) } else { map_x(x) };
                    let ty = if t == "note" { map_y(y + 18.0) } else { map_y(y + fs * PT_TO_MM / scale) };
                    let trgb = if t == "note" { (0.09, 0.09, 0.09) } else { rgb };
                    pdf.draw_text_at(tx, ty, &line, FontKind::Regular, fs, trgb);
                }
            }
            _ => {}
        }
    }

    pdf.y = box_bottom - 3.5;
}

fn wrap_text(text: &str, max_w_mm: f32, kind: FontKind, size_pt: f32) -> Vec<String> {
    let max_chars = ((max_w_mm / kind.avg_char_mm(size_pt)).floor() as usize).max(12);
    let mut lines = Vec::new();
    for raw_line in text.split('\n') {
        if raw_line.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in raw_line.split_whitespace() {
            if current.is_empty() {
                if word.chars().count() > max_chars {
                    for chunk in word.chars().collect::<Vec<_>>().chunks(max_chars) {
                        lines.push(chunk.iter().collect());
                    }
                } else {
                    current.push_str(word);
                }
            } else if current.chars().count() + 1 + word.chars().count() <= max_chars {
                current.push(' ');
                current.push_str(word);
            } else {
                lines.push(std::mem::take(&mut current));
                if word.chars().count() > max_chars {
                    for chunk in word.chars().collect::<Vec<_>>().chunks(max_chars) {
                        lines.push(chunk.iter().collect());
                    }
                } else {
                    current.push_str(word);
                }
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn sanitize_winansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '—' => out.push_str("--"),
            '–' | '·' => out.push('-'),
            '’' | '‘' => out.push('\''),
            '“' | '”' => out.push('"'),
            '•' => out.push('*'),
            '…' => out.push_str("..."),
            '\u{00A0}' => out.push(' '),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c if (c as u32) <= 0xFF => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use yrs::{MapPrelim, Transact, XmlElementPrelim, XmlFragment, XmlTextPrelim};

    #[test]
    fn renders_valid_pdf_for_note_with_canvas_and_image() {
        let mut doc = Doc::new();
        text::import_markdown(&mut doc, Some("Sample PDF"), "Hello world.\n\n- Item one");
        let frag = doc.get_or_insert_xml_fragment("default");
        let canvases = doc.get_or_insert_map("canvases");
        {
            let mut txn = doc.transact_mut();
            let c = frag.push_back(&mut txn, XmlElementPrelim::empty("canvasBlock"));
            c.insert_attribute(&mut txn, "canvasId", "c1");
            c.insert_attribute(&mut txn, "title", "Diagram");
            let shapes = canvases.insert(&mut txn, "c1", MapPrelim::default());
            let rect = shapes.insert(&mut txn, "r1", MapPrelim::default());
            rect.insert(&mut txn, "type", "rect");
            rect.insert(&mut txn, "x", 10.0);
            rect.insert(&mut txn, "y", 10.0);
            rect.insert(&mut txn, "w", 100.0);
            rect.insert(&mut txn, "h", 60.0);

            let f = frag.push_back(&mut txn, XmlElementPrelim::empty("fileBlock"));
            f.insert_attribute(&mut txn, "fileId", "img1");
            f.insert_attribute(&mut txn, "name", "photo.png");
            f.insert_attribute(&mut txn, "mime", "image/png");
        }
        let mut assets = HashMap::new();
        assets.insert(
            "img1".to_string(),
            DecodedImage {
                width: 2,
                height: 2,
                rgb: vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0],
            },
        );
        let bytes = render_with_assets(&doc, &assets);
        assert!(bytes.starts_with(b"%PDF-1."));
        assert!(bytes.windows(5).any(|w| w == b"%%EOF"));
    }

    #[test]
    fn derives_youtube_thumbnail_urls() {
        assert_eq!(
            youtube_thumbnail_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ").as_deref(),
            Some("https://img.youtube.com/vi/dQw4w9WgXcQ/hqdefault.jpg")
        );
        assert_eq!(
            youtube_thumbnail_url("https://youtu.be/dQw4w9WgXcQ?t=12").as_deref(),
            Some("https://img.youtube.com/vi/dQw4w9WgXcQ/hqdefault.jpg")
        );
    }

    #[test]
    fn paginates_long_notes() {
        let doc = Doc::new();
        let frag = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            for n in 0..80 {
                let p = frag.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
                p.push_back(&mut txn, XmlTextPrelim::new(&format!("Paragraph number {n} with enough text.")));
            }
        }
        let bytes = render(&doc);
        let s = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"%PDF-1."));
        assert!(s.contains("/Count 2") || s.contains("/Count 3"));
    }
}
