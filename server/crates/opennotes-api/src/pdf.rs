//! Pure-Rust PDF 1.4 generator for exporting notes (including canvases, images, and YouTube/link previews).
use crate::{pdf_img::PdfImage, text};
use serde_json::Value;
use std::collections::HashMap;
use yrs::{
    Any, Doc, Map, MapRef, Out, ReadTxn, Text, Transact, Xml,
    types::text::YChange,
    types::xml::{XmlElementRef, XmlFragment, XmlOut},
};

const PAGE_W: f32 = 595.0; // A4 width in pt
const PAGE_H: f32 = 842.0; // A4 height in pt
const MARGIN_X: f32 = 54.0;
const MARGIN_TOP: f32 = 56.0;
const MARGIN_BOTTOM: f32 = 52.0;
const CONTENT_W: f32 = PAGE_W - MARGIN_X * 2.0;

#[derive(Clone, Copy)]
enum Font {
    Regular,
    Bold,
    Mono,
}

impl Font {
    fn resource(self) -> &'static str {
        match self {
            Font::Regular => "/F1",
            Font::Bold => "/F2",
            Font::Mono => "/F3",
        }
    }

    fn avg_char_width(self, size: f32) -> f32 {
        let factor = match self {
            Font::Regular => 0.49,
            Font::Bold => 0.53,
            Font::Mono => 0.60,
        };
        size * factor
    }
}

/// Asset keys to preload before rendering a PDF.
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

struct PdfBuilder<'a> {
    pages: Vec<String>,
    cur: String,
    y: f32,
    images: Vec<&'a PdfImage>,
    image_map: HashMap<String, usize>,
}

impl<'a> PdfBuilder<'a> {
    fn new() -> Self {
        Self {
            pages: Vec::new(),
            cur: String::new(),
            y: PAGE_H - MARGIN_TOP,
            images: Vec::new(),
            image_map: HashMap::new(),
        }
    }

    fn register_image(&mut self, key: &str, img: &'a PdfImage) -> String {
        if let Some(&idx) = self.image_map.get(key) {
            return format!("/Im{}", idx + 1);
        }
        let idx = self.images.len();
        self.images.push(img);
        self.image_map.insert(key.to_string(), idx);
        format!("/Im{}", idx + 1)
    }

    fn new_page(&mut self) {
        if !self.cur.is_empty() {
            self.pages.push(std::mem::take(&mut self.cur));
        }
        self.y = PAGE_H - MARGIN_TOP;
    }

    fn ensure_space(&mut self, needed: f32) {
        if self.y - needed < MARGIN_BOTTOM {
            self.new_page();
        }
    }

    fn draw_line(&mut self, x: f32, text: &str, font: Font, size: f32, leading: f32, rgb: (f32, f32, f32)) {
        self.ensure_space(leading);
        let escaped = pdf_escape(text);
        self.cur.push_str(&format!(
            "BT {} {:.1} Tf {:.3} {:.3} {:.3} rg 1 0 0 1 {:.1} {:.1} Tm ({}) Tj ET\n",
            font.resource(),
            size,
            rgb.0,
            rgb.1,
            rgb.2,
            x,
            self.y,
            escaped
        ));
        self.y -= leading;
    }

    fn draw_text_at(&mut self, x: f32, y: f32, text: &str, font: Font, size: f32, rgb: (f32, f32, f32)) {
        let escaped = pdf_escape(text);
        self.cur.push_str(&format!(
            "BT {} {:.1} Tf {:.3} {:.3} {:.3} rg 1 0 0 1 {:.1} {:.1} Tm ({}) Tj ET\n",
            font.resource(),
            size,
            rgb.0,
            rgb.1,
            rgb.2,
            x,
            y,
            escaped
        ));
    }

    fn draw_rule(&mut self, y: f32, x1: f32, x2: f32, width: f32, rgb: (f32, f32, f32)) {
        self.cur.push_str(&format!(
            "q {:.2} w {:.3} {:.3} {:.3} RG {:.1} {:.1} m {:.1} {:.1} l S Q\n",
            width, rgb.0, rgb.1, rgb.2, x1, y, x2, y
        ));
    }

    fn draw_rect_fill(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: (f32, f32, f32)) {
        self.cur.push_str(&format!(
            "q {:.3} {:.3} {:.3} rg {:.1} {:.1} {:.1} {:.1} re f Q\n",
            rgb.0, rgb.1, rgb.2, x, y, w, h
        ));
    }

    fn draw_rect_stroke(&mut self, x: f32, y: f32, w: f32, h: f32, lw: f32, rgb: (f32, f32, f32)) {
        self.cur.push_str(&format!(
            "q {:.2} w {:.3} {:.3} {:.3} RG {:.1} {:.1} {:.1} {:.1} re S Q\n",
            lw, rgb.0, rgb.1, rgb.2, x, y, w, h
        ));
    }

    fn draw_image_box(&mut self, key: &str, img: &'a PdfImage, x: f32, y_bottom: f32, w: f32, h: f32) {
        let name = self.register_image(key, img);
        self.cur.push_str(&format!(
            "q {:.2} 0 0 {:.2} {:.2} {:.2} cm {name} Do Q\n",
            w, h, x, y_bottom
        ));
    }

    fn write_wrapped(&mut self, x: f32, max_w: f32, text: &str, font: Font, size: f32, leading: f32, rgb: (f32, f32, f32)) {
        for line in wrap_text(text, max_w, font, size) {
            self.draw_line(x, &line, font, size, leading, rgb);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if !self.cur.is_empty() || self.pages.is_empty() {
            self.pages.push(std::mem::take(&mut self.cur));
        }

        let total_pages = self.pages.len();
        for (idx, page) in self.pages.iter_mut().enumerate() {
            let footer = format!("Page {} of {}", idx + 1, total_pages);
            page.push_str(&format!(
                "BT /F1 8.5 Tf 0.45 0.45 0.44 rg 1 0 0 1 {:.1} {:.1} Tm ({}) Tj ET\n",
                MARGIN_X,
                28.0,
                pdf_escape(&footer)
            ));
        }

        // Objects:
        // 1: Catalog
        // 2: Pages
        // 3..5: Fonts (F1, F2, F3)
        // 6..6+img_count-1: Image XObjects
        // remaining: Page + Content pairs
        let img_count = self.images.len();
        let first_page_obj = 6 + img_count;
        let mut objects: Vec<Vec<u8>> = Vec::new();
        let mut page_ids = Vec::with_capacity(total_pages);
        for i in 0..total_pages {
            page_ids.push(first_page_obj + i * 2);
        }

        let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
        objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
        objects.push(format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), total_pages).into_bytes());
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>".to_vec());

        let mut xobject_entries = Vec::with_capacity(img_count);
        for (idx, img) in self.images.iter().enumerate() {
            let obj_id = 6 + idx;
            xobject_entries.push(format!("/Im{} {obj_id} 0 R", idx + 1));
            let mut dict = format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {} /BitsPerComponent {} /Length {}",
                img.width,
                img.height,
                img.color_space,
                img.bits,
                img.data.len()
            );
            if let Some(f) = img.filter {
                dict.push_str(&format!(" /Filter {f}"));
            }
            if let Some(dp) = &img.decode_parms {
                dict.push_str(&format!(" /DecodeParms {dp}"));
            }
            dict.push_str(" >>\nstream\n");
            let mut obj_bytes = dict.into_bytes();
            obj_bytes.extend_from_slice(&img.data);
            obj_bytes.extend_from_slice(b"\nendstream");
            objects.push(obj_bytes);
        }

        let xobject_res = if xobject_entries.is_empty() {
            String::new()
        } else {
            format!(" /XObject << {} >>", xobject_entries.join(" "))
        };

        for (i, content) in self.pages.iter().enumerate() {
            let page_id = first_page_obj + i * 2;
            let content_id = page_id + 1;
            let page_obj = format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W:.0} {PAGE_H:.0}] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >>{xobject_res} >> /Contents {content_id} 0 R >>"
            );
            let stream_bytes = content.as_bytes();
            let content_obj = format!(
                "<< /Length {} >>\nstream\n{}endstream",
                stream_bytes.len(),
                content
            );
            objects.push(page_obj.into_bytes());
            objects.push(content_obj.into_bytes());
        }

        let mut out = Vec::new();
        out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
        let mut offsets = Vec::with_capacity(objects.len());
        for (i, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }

        let xref_pos = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for off in offsets {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        out
    }
}

/// Renders a `yrs::Doc` into a PDF without external assets (used in tests).
#[allow(dead_code)]
pub fn render(doc: &Doc) -> Vec<u8> {
    render_with_assets(doc, &HashMap::new())
}

/// Renders a `yrs::Doc` into a multi-page A4 PDF, embedding preloaded images, canvases, and link thumbnails.
pub fn render_with_assets(doc: &Doc, assets: &HashMap<String, PdfImage>) -> Vec<u8> {
    let mut pdf = PdfBuilder::new();
    let ink = (0.09, 0.09, 0.09);

    let title = text::meta(doc, "title");
    if !title.is_empty() {
        pdf.write_wrapped(MARGIN_X, CONTENT_W, &title, Font::Bold, 20.0, 25.0, ink);
        pdf.draw_rule(pdf.y + 4.0, MARGIN_X, PAGE_W - MARGIN_X, 0.75, (0.88, 0.88, 0.87));
        pdf.y -= 10.0;
    }

    let tabs = text::tabs(doc);
    let canvases = doc.get_or_insert_map("canvases");
    let txn = doc.transact();
    for (name, frag) in &tabs {
        if tabs.len() > 1 {
            pdf.y -= 6.0;
            let label = if name.trim().is_empty() { "Untitled" } else { name.trim() };
            pdf.write_wrapped(MARGIN_X, CONTENT_W, label, Font::Bold, 14.5, 19.0, ink);
            pdf.y -= 2.0;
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

fn render_node<'a, T: ReadTxn>(
    txn: &T,
    canvases: &MapRef,
    n: XmlOut,
    assets: &'a HashMap<String, PdfImage>,
    pdf: &mut PdfBuilder<'a>,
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
                    1 => (18.0, 23.0, 8.0),
                    2 => (14.5, 19.0, 7.0),
                    _ => (12.0, 16.0, 5.0),
                };
                pdf.y -= gap;
                pdf.write_wrapped(MARGIN_X, CONTENT_W, inner.trim(), Font::Bold, size, leading, ink);
                pdf.y -= 2.0;
            }
        }
        "paragraph" => {
            let mut inner = String::new();
            e.children(txn).for_each(|c| plain_text(txn, c, &mut inner));
            if inner.trim().is_empty() {
                pdf.y -= 6.0;
            } else {
                pdf.write_wrapped(MARGIN_X, CONTENT_W, inner.trim(), Font::Regular, 10.5, 15.0, ink);
                pdf.y -= 4.0;
            }
        }
        "horizontalRule" => {
            pdf.ensure_space(16.0);
            pdf.draw_rule(pdf.y + 4.0, MARGIN_X, PAGE_W - MARGIN_X, 0.6, (0.85, 0.85, 0.84));
            pdf.y -= 12.0;
        }
        "blockMath" => {
            let latex = attr_str(txn, &e, "latex");
            if !latex.trim().is_empty() {
                pdf.y -= 4.0;
                pdf.write_wrapped(MARGIN_X + 24.0, CONTENT_W - 48.0, &format!("$$ {} $$", latex.trim()), Font::Mono, 10.0, 15.0, ink);
                pdf.y -= 4.0;
            }
        }
        "codeBlock" | "mermaid" | "runbook" => {
            let mut code = String::new();
            e.children(txn).for_each(|c| plain_text(txn, c, &mut code));
            let mut code_lines = Vec::new();
            for line in code.lines() {
                code_lines.extend(wrap_text(line, CONTENT_W - 16.0, Font::Mono, 9.0));
            }
            if !code_lines.is_empty() {
                let leading = 13.0;
                let block_h = code_lines.len() as f32 * leading + 12.0;
                pdf.ensure_space(block_h.min(120.0));
                let start_y = pdf.y + 8.0;
                let box_h = (code_lines.len() as f32 * leading + 10.0).min(start_y - MARGIN_BOTTOM);
                pdf.draw_rect_fill(MARGIN_X, start_y - box_h, CONTENT_W, box_h, (0.96, 0.96, 0.95));
                for cl in code_lines {
                    pdf.draw_line(MARGIN_X + 8.0, &cl, Font::Mono, 9.0, leading, ink);
                }
                pdf.y -= 8.0;
            }
        }
        "blockquote" | "callout" | "aiSource" => {
            let mut inner = String::new();
            e.children(txn).for_each(|c| plain_text(txn, c, &mut inner));
            if !inner.trim().is_empty() {
                let start_y = pdf.y + 8.0;
                pdf.write_wrapped(MARGIN_X + 12.0, CONTENT_W - 14.0, inner.trim(), Font::Regular, 10.5, 15.0, muted);
                let end_y = pdf.y + 4.0;
                if start_y > end_y {
                    pdf.cur.push_str(&format!(
                        "q 2.0 w 0.80 0.80 0.78 RG {:.1} {:.1} m {:.1} {:.1} l S Q\n",
                        MARGIN_X + 2.0,
                        start_y,
                        MARGIN_X + 2.0,
                        end_y
                    ));
                }
                pdf.y -= 4.0;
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
                let wrapped = wrap_text(inner.trim(), CONTENT_W - 20.0, Font::Regular, 10.5);
                for (widx, wline) in wrapped.into_iter().enumerate() {
                    if widx == 0 {
                        pdf.ensure_space(15.0);
                        let y_before = pdf.y;
                        pdf.draw_line(MARGIN_X + 2.0, &bullet, Font::Regular, 10.5, 15.0, muted);
                        pdf.y = y_before;
                    }
                    pdf.draw_line(MARGIN_X + 20.0, &wline, Font::Regular, 10.5, 15.0, ink);
                }
            }
            pdf.y -= 4.0;
        }
        "fileBlock" => {
            let file_id = attr_str(txn, &e, "fileId");
            let name = attr_str(txn, &e, "name");
            let mime = attr_str(txn, &e, "mime");
            if let Some(img) = assets.get(&file_id) {
                render_embedded_image(&file_id, img, if name.is_empty() { None } else { Some(&name) }, pdf);
            } else if !file_id.is_empty() {
                pdf.write_wrapped(MARGIN_X, CONTENT_W, &format!("[File \"{name}\" ({mime})]"), Font::Regular, 10.0, 14.0, muted);
                pdf.y -= 4.0;
            }
        }
        "linkCard" => {
            let url = attr_str(txn, &e, "url");
            let title = attr_str(txn, &e, "title");
            let image_attr = attr_str(txn, &e, "image");
            let img = assets
                .get(&image_attr)
                .or_else(|| youtube_thumbnail_url(&url).and_then(|u| assets.get(&u)));
            render_link_card(img, &image_attr, &title, &url, pdf);
        }
        "clip" => {
            let url = attr_str(txn, &e, "url");
            let mut inner = String::new();
            e.children(txn).for_each(|c| plain_text(txn, c, &mut inner));
            let yt = youtube_thumbnail_url(&url);
            let img = yt.as_ref().and_then(|u| assets.get(u));
            render_link_card(img, yt.as_deref().unwrap_or(""), inner.trim(), &url, pdf);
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
                    pdf.write_wrapped(MARGIN_X, CONTENT_W, &cells.join("  |  "), Font::Regular, 9.5, 14.0, ink);
                }
            }
            pdf.y -= 6.0;
        }
        _ => {
            e.children(txn).for_each(|c| render_node(txn, canvases, c, assets, pdf));
        }
    }
}

fn render_embedded_image<'a>(key: &str, img: &'a PdfImage, caption: Option<&str>, pdf: &mut PdfBuilder<'a>) {
    let max_h = 320.0;
    let aspect = (img.height as f32) / (img.width.max(1) as f32);
    let mut draw_w = CONTENT_W.min(img.width as f32 * 0.75);
    let mut draw_h = draw_w * aspect;
    if draw_h > max_h {
        draw_h = max_h;
        draw_w = draw_h / aspect.max(0.01);
    }
    let extra = if caption.is_some() { 18.0 } else { 8.0 };
    pdf.ensure_space(draw_h + extra);
    let y_bottom = pdf.y - draw_h;
    pdf.draw_image_box(key, img, MARGIN_X, y_bottom, draw_w, draw_h);
    pdf.y = y_bottom - 6.0;
    if let Some(cap) = caption {
        pdf.draw_line(MARGIN_X, cap, Font::Regular, 8.5, 12.0, (0.45, 0.45, 0.44));
    }
    pdf.y -= 6.0;
}

fn render_link_card<'a>(img: Option<&'a PdfImage>, img_key: &str, title: &str, url: &str, pdf: &mut PdfBuilder<'a>) {
    let thumb_h = if img.is_some() { 130.0 } else { 0.0 };
    let text_h = 34.0;
    let total_h = thumb_h + text_h;
    pdf.ensure_space(total_h + 10.0);
    let top_y = pdf.y;
    let box_y = top_y - total_h;
    pdf.draw_rect_fill(MARGIN_X, box_y, CONTENT_W, total_h, (0.98, 0.98, 0.97));
    pdf.draw_rect_stroke(MARGIN_X, box_y, CONTENT_W, total_h, 0.6, (0.85, 0.85, 0.84));
    if let Some(im) = img {
        let aspect = (im.height as f32) / (im.width.max(1) as f32);
        let draw_h = thumb_h;
        let draw_w = (draw_h / aspect.max(0.01)).min(CONTENT_W);
        let x_off = MARGIN_X + (CONTENT_W - draw_w) / 2.0;
        pdf.draw_image_box(img_key, im, x_off, top_y - draw_h, draw_w, draw_h);
    }
    let label = if title.trim().is_empty() { url } else { title.trim() };
    let label_short: String = label.chars().take(72).collect();
    let url_short: String = url.chars().take(80).collect();
    pdf.draw_text_at(MARGIN_X + 10.0, box_y + 19.0, &label_short, Font::Bold, 9.5, (0.09, 0.09, 0.09));
    pdf.draw_text_at(MARGIN_X + 10.0, box_y + 7.0, &url_short, Font::Regular, 8.0, (0.38, 0.38, 0.37));
    pdf.y = box_y - 10.0;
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

fn render_canvas<'a, T: ReadTxn>(
    txn: &T,
    canvases: &MapRef,
    canvas_id: &str,
    title: &str,
    assets: &'a HashMap<String, PdfImage>,
    pdf: &mut PdfBuilder<'a>,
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
    let pad = 16.0;
    let max_box_h = 260.0;
    let scale = ((CONTENT_W - pad * 2.0) / bw)
        .min((max_box_h - pad * 2.0) / bh)
        .min(1.5);
    let box_h = (bh * scale + pad * 2.0).max(80.0);

    if !title.trim().is_empty() {
        pdf.ensure_space(box_h + 24.0);
        pdf.draw_line(MARGIN_X, title.trim(), Font::Bold, 10.0, 14.0, (0.38, 0.38, 0.37));
    } else {
        pdf.ensure_space(box_h + 10.0);
    }

    let box_top = pdf.y;
    let box_bottom = box_top - box_h;
    pdf.draw_rect_fill(MARGIN_X, box_bottom, CONTENT_W, box_h, (0.98, 0.98, 0.97));
    pdf.draw_rect_stroke(MARGIN_X, box_bottom, CONTENT_W, box_h, 0.6, (0.85, 0.85, 0.84));

    let offset_x = MARGIN_X + (CONTENT_W - bw * scale) / 2.0 - min_x * scale;
    let map_x = |cx: f32| offset_x + cx * scale;
    let map_y = |cy: f32| box_top - pad - (cy - min_y) * scale;

    for s in &shapes {
        let t = s["type"].as_str().unwrap_or("");
        let (x, y) = (num(&s["x"], 0.0), num(&s["y"], 0.0));
        let (w, h) = (num(&s["w"], 80.0), num(&s["h"], 30.0));
        let rgb = hex_rgb(s["color"].as_str().unwrap_or("#171717"));
        let sw = (num(&s["size"], 2.0) * scale).clamp(0.6, 4.0);
        let filled = s["fill"].as_bool().unwrap_or(false);

        match t {
            "rect" => {
                let px = map_x(x);
                let py = map_y(y + h);
                let pw = w * scale;
                let ph = h * scale;
                if filled {
                    let soft = (rgb.0 * 0.2 + 0.8, rgb.1 * 0.2 + 0.8, rgb.2 * 0.2 + 0.8);
                    pdf.draw_rect_fill(px, py, pw, ph, soft);
                }
                pdf.draw_rect_stroke(px, py, pw, ph, sw, rgb);
            }
            "frame" => {
                let px = map_x(x);
                let py = map_y(y + h);
                pdf.draw_rect_fill(px, py, w * scale, h * scale, (0.96, 0.96, 0.95));
                pdf.draw_rect_stroke(px, py, w * scale, h * scale, 0.8, (0.66, 0.64, 0.62));
            }
            "ellipse" => {
                let cx = map_x(x + w / 2.0);
                let cy = map_y(y + h / 2.0);
                let rx = (w * scale / 2.0).abs();
                let ry = (h * scale / 2.0).abs();
                let k = 0.552_284_8;
                let (ox, oy) = (rx * k, ry * k);
                let path = format!(
                    "{:.2} {:.2} m {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
                    cx + rx, cy,
                    cx + rx, cy + oy, cx + ox, cy + ry, cx, cy + ry,
                    cx - ox, cy + ry, cx - rx, cy + oy, cx - rx, cy,
                    cx - rx, cy - oy, cx - ox, cy - ry, cx, cy - ry,
                    cx + ox, cy - ry, cx + rx, cy - oy, cx + rx, cy,
                );
                if filled {
                    let soft = (rgb.0 * 0.2 + 0.8, rgb.1 * 0.2 + 0.8, rgb.2 * 0.2 + 0.8);
                    pdf.cur.push_str(&format!("q {:.3} {:.3} {:.3} rg {path} f Q\n", soft.0, soft.1, soft.2));
                }
                pdf.cur.push_str(&format!("q {sw:.2} w {:.3} {:.3} {:.3} RG {path} S Q\n", rgb.0, rgb.1, rgb.2));
            }
            "line" | "arrow" => {
                let (x1, y1) = (map_x(num(&s["start"]["x"], x)), map_y(num(&s["start"]["y"], y)));
                let (x2, y2) = (map_x(num(&s["end"]["x"], x)), map_y(num(&s["end"]["y"], y)));
                pdf.cur.push_str(&format!(
                    "q {sw:.2} w 1 J {:.3} {:.3} {:.3} RG {x1:.2} {y1:.2} m {x2:.2} {y2:.2} l S Q\n",
                    rgb.0, rgb.1, rgb.2
                ));
                if t == "arrow" {
                    let dx = x2 - x1;
                    let dy = y2 - y1;
                    let len = (dx * dx + dy * dy).sqrt().max(1.0);
                    let (ux, uy) = (dx / len, dy / len);
                    let head = 7.0;
                    let (lx, ly) = (x2 - ux * head + uy * 3.5, y2 - uy * head - ux * 3.5);
                    let (rx, ry) = (x2 - ux * head - uy * 3.5, y2 - uy * head + ux * 3.5);
                    pdf.cur.push_str(&format!(
                        "q {:.3} {:.3} {:.3} rg {x2:.2} {y2:.2} m {lx:.2} {ly:.2} l {rx:.2} {ry:.2} l f Q\n",
                        rgb.0, rgb.1, rgb.2
                    ));
                }
            }
            "draw" => {
                if let Some(pts) = s["points"].as_array() {
                    let mut path = String::new();
                    for (idx, chunk) in pts.chunks(3).enumerate() {
                        if chunk.len() >= 2 {
                            let px = map_x(x + num(&chunk[0], 0.0));
                            let py = map_y(y + num(&chunk[1], 0.0));
                            path.push_str(&format!("{px:.2} {py:.2} {} ", if idx == 0 { "m" } else { "l" }));
                        }
                    }
                    if !path.is_empty() {
                        pdf.cur.push_str(&format!(
                            "q {sw:.2} w 1 J 1 j {:.3} {:.3} {:.3} RG {path}S Q\n",
                            rgb.0, rgb.1, rgb.2
                        ));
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
                    pdf.draw_image_box(id, im, map_x(x), map_y(y + h), w * scale, h * scale);
                }
            }
            "text" | "note" | "math" => {
                let txt = if t == "math" {
                    format!("${}$", s["latex"].as_str().unwrap_or(""))
                } else {
                    s["text"].as_str().unwrap_or("").to_string()
                };
                if t == "note" {
                    let px = map_x(x);
                    let py = map_y(y + h);
                    pdf.draw_rect_fill(px, py, w * scale, h * scale, (0.996, 0.941, 0.541));
                    pdf.draw_rect_stroke(px, py, w * scale, h * scale, 0.6, (0.918, 0.702, 0.031));
                }
                if !txt.trim().is_empty() {
                    let fs = (num(&s["fontSize"], if t == "note" { 13.0 } else { 16.0 }) * scale).clamp(7.0, 18.0);
                    let line: String = txt.lines().next().unwrap_or("").chars().take(48).collect();
                    let tx = if t == "note" { map_x(x + 8.0) } else { map_x(x) };
                    let ty = if t == "note" { map_y(y + 18.0) } else { map_y(y + fs / scale) };
                    let trgb = if t == "note" { (0.09, 0.09, 0.09) } else { rgb };
                    pdf.draw_text_at(tx, ty, &line, Font::Regular, fs, trgb);
                }
            }
            _ => {}
        }
    }

    pdf.y = box_bottom - 10.0;
}

fn wrap_text(text: &str, max_w: f32, font: Font, size: f32) -> Vec<String> {
    let max_chars = ((max_w / font.avg_char_width(size)).floor() as usize).max(12);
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

fn pdf_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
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
            f.insert_attribute(&mut txn, "name", "photo.jpg");
            f.insert_attribute(&mut txn, "mime", "image/jpeg");
        }
        let mut assets = HashMap::new();
        assets.insert(
            "img1".to_string(),
            PdfImage {
                width: 100,
                height: 50,
                color_space: "/DeviceRGB",
                bits: 8,
                filter: Some("/DCTDecode"),
                decode_parms: None,
                data: vec![0xFF, 0xD8, 0xFF, 0xD9],
            },
        );
        let bytes = render_with_assets(&doc, &assets);
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.starts_with("%PDF-1.4\n"));
        assert!(s.contains("/Subtype /Image"));
        assert!(s.contains("/Im1 Do"));
        assert!(s.contains("(Diagram) Tj"));
        assert!(s.ends_with("%%EOF\n"));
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
        assert!(s.contains("Page 1 of "));
        assert!(!s.contains("Page 1 of 1)"));
        assert!(s.contains("Page 2 of "));
    }
}
