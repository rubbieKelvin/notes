//! Generates and caches 1200x630 SVG social-card thumbnails for public notes in ObjectStore (S3 or fs).
use crate::{AppError, AppState, Res, sync, text};
use axum::http::StatusCode;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use object_store::{ObjectStoreExt, path::Path as StorePath};
use serde_json::Value;
use uuid::Uuid;
use yrs::{
    Any, Doc, Map, MapRef, Out, ReadTxn, Transact, Update, Xml, XmlFragment, XmlOut,
    updates::decoder::Decode,
};

const W: f64 = 1200.0;
const H: f64 = 630.0;
const PREVIEW_H: f64 = 420.0;

pub fn key(doc_id: Uuid) -> StorePath {
    StorePath::from(format!("thumbnails/{doc_id}.svg"))
}

fn store_err(e: object_store::Error) -> AppError {
    tracing::error!(error = %e, "thumbnail storage error");
    AppError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "couldn't reach thumbnail storage",
    )
}

/// Returns the cached thumbnail from ObjectStore if newer than `updated_at`, otherwise generates and stores it.
pub async fn get_or_generate(
    s: &AppState,
    doc_id: Uuid,
    title: &str,
    description: &str,
    author: &str,
    updated_at: DateTime<Utc>,
) -> Res<Vec<u8>> {
    let k = key(doc_id);
    if let Ok(res) = s.store.get(&k).await {
        if res.meta.last_modified >= updated_at {
            if let Ok(bytes) = res.bytes().await {
                return Ok(bytes.to_vec());
            }
        }
    }
    let bytes = generate(s, doc_id, title, description, author).await?;
    s.store
        .put(&k, bytes.clone().into())
        .await
        .map_err(store_err)?;
    Ok(bytes)
}

/// Best-effort regeneration when a note is published.
pub async fn refresh(s: &AppState, doc_id: Uuid, title: &str, description: &str, author: &str) {
    if let Ok(bytes) = generate(s, doc_id, title, description, author).await {
        let _ = s.store.put(&key(doc_id), bytes.into()).await;
    }
}

pub async fn delete(s: &AppState, doc_id: Uuid) {
    let _ = s.store.delete(&key(doc_id)).await;
}

enum Preview {
    Canvas(String),
    Image { mime: String, data_b64: String },
    Fallback,
}

enum FoundBlock {
    Canvas(String),
    Image { file_id: String, mime: String },
}

fn find_first_visual(doc: &Doc) -> Option<FoundBlock> {
    let tabs = text::tabs(doc);
    let canvases = doc.get_or_insert_map("canvases");
    let txn = doc.transact();
    for (_, frag) in &tabs {
        if let Some(found) = walk_fragment(&txn, &canvases, frag) {
            return Some(found);
        }
    }
    None
}

fn to_str(o: Option<Out>) -> String {
    match o {
        Some(Out::Any(Any::String(s))) => s.to_string(),
        _ => String::new(),
    }
}

fn walk_fragment<T: ReadTxn>(txn: &T, canvases: &MapRef, frag: &yrs::XmlFragmentRef) -> Option<FoundBlock> {
    for child in frag.children(txn) {
        if let Some(found) = walk_xml(txn, canvases, child) {
            return Some(found);
        }
    }
    None
}

fn walk_xml<T: ReadTxn>(txn: &T, canvases: &MapRef, item: XmlOut) -> Option<FoundBlock> {
    let XmlOut::Element(el) = item else {
        return None;
    };
    match el.tag().as_ref() {
        "canvasBlock" => {
            let cid = to_str(el.get_attribute(txn, "canvasId"));
            if !cid.is_empty() {
                if let Some(Out::YMap(shapes)) = canvases.get(txn, &cid) {
                    if shapes.len(txn) > 0 {
                        return Some(FoundBlock::Canvas(cid));
                    }
                }
            }
        }
        "fileBlock" => {
            let fid = to_str(el.get_attribute(txn, "fileId"));
            let mime = to_str(el.get_attribute(txn, "mime"));
            if !fid.is_empty() && mime.starts_with("image/") {
                return Some(FoundBlock::Image { file_id: fid, mime });
            }
        }
        _ => {}
    }
    for child in el.children(txn) {
        if let Some(found) = walk_xml(txn, canvases, child) {
            return Some(found);
        }
    }
    None
}

async fn generate(
    s: &AppState,
    doc_id: Uuid,
    title: &str,
    description: &str,
    author: &str,
) -> Res<Vec<u8>> {
    let raw = sync::snapshot(s, doc_id).await?;
    let doc = Doc::new();
    if let Ok(u) = Update::decode_v1(&raw) {
        let _ = doc.transact_mut().apply_update(u);
    }
    let preview = match find_first_visual(&doc) {
        Some(FoundBlock::Canvas(cid)) => match render_canvas(&doc, &cid) {
            Some(svg) => Preview::Canvas(svg),
            None => Preview::Fallback,
        },
        Some(FoundBlock::Image { file_id, mime }) => {
            match s.store.get(&StorePath::from(file_id)).await {
                Ok(obj) => match obj.bytes().await {
                    Ok(bytes) => Preview::Image {
                        mime,
                        data_b64: STANDARD.encode(&bytes),
                    },
                    Err(_) => Preview::Fallback,
                },
                Err(_) => Preview::Fallback,
            }
        }
        None => Preview::Fallback,
    };
    Ok(render_card_svg(doc_id, title, description, author, preview).into_bytes())
}

fn num(v: &Value, fallback: f64) -> f64 {
    v.as_f64().unwrap_or(fallback)
}

fn shape_to_json<T: ReadTxn>(txn: &T, m: &MapRef) -> Value {
    let mut map = serde_json::Map::new();
    for (k, v) in m.iter(txn) {
        if let Out::Any(a) = v {
            let mut buf = String::new();
            a.to_json(&mut buf);
            if let Ok(val) = serde_json::from_str::<Value>(&buf) {
                map.insert(k.to_string(), val);
            }
        }
    }
    Value::Object(map)
}

fn render_canvas(doc: &Doc, canvas_id: &str) -> Option<String> {
    let canvases = doc.get_or_insert_map("canvases");
    let txn = doc.transact();
    let Out::YMap(shapes_map) = canvases.get(&txn, canvas_id)? else {
        return None;
    };
    let mut shapes: Vec<Value> = shapes_map
        .iter(&txn)
        .filter_map(|(_, v)| match v {
            Out::YMap(m) => Some(shape_to_json(&txn, &m)),
            _ => None,
        })
        .collect();
    if shapes.is_empty() {
        return None;
    }
    shapes.sort_by(|a, b| {
        num(&a["index"], 0.0)
            .partial_cmp(&num(&b["index"], 0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let (mut min_x, mut min_y, mut max_x, mut max_y) =
        (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut expand = |x: f64, y: f64| {
        if x.is_finite() && y.is_finite() {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    };

    for s in &shapes {
        let t = s["type"].as_str().unwrap_or("");
        let (x, y) = (num(&s["x"], 0.0), num(&s["y"], 0.0));
        match t {
            "line" | "arrow" => {
                expand(num(&s["start"]["x"], x), num(&s["start"]["y"], y));
                expand(num(&s["end"]["x"], x), num(&s["end"]["y"], y));
            }
            "draw" => {
                if let Some(pts) = s["points"].as_array() {
                    for chunk in pts.chunks(3) {
                        if chunk.len() >= 2 {
                            expand(x + num(&chunk[0], 0.0), y + num(&chunk[1], 0.0));
                        }
                    }
                }
            }
            _ => {
                let w = num(&s["w"], 80.0).max(20.0);
                let h = num(&s["h"], 30.0).max(20.0);
                expand(x, y);
                expand(x + w, y + h);
            }
        }
    }
    if !min_x.is_finite() {
        return None;
    }
    let bw = (max_x - min_x).max(1.0);
    let bh = (max_y - min_y).max(1.0);
    let pad = 36.0;
    let scale = ((W - pad * 2.0) / bw)
        .min((PREVIEW_H - pad * 2.0) / bh)
        .min(2.0);
    let tx = (W - bw * scale) / 2.0 - min_x * scale;
    let ty = (PREVIEW_H - bh * scale) / 2.0 - min_y * scale;

    let mut body = String::new();
    for s in &shapes {
        let t = s["type"].as_str().unwrap_or("");
        let (x, y) = (num(&s["x"], 0.0), num(&s["y"], 0.0));
        let w = num(&s["w"], 80.0);
        let h = num(&s["h"], 30.0);
        let color = xml_escape(s["color"].as_str().unwrap_or("#171717"));
        let sw = num(&s["size"], 3.0).max(1.0);
        let filled = s["fill"].as_bool().unwrap_or(false);
        let fill = if filled {
            format!("fill=\"{color}\" fill-opacity=\"0.18\"")
        } else {
            "fill=\"none\"".to_string()
        };
        match t {
            "rect" => body.push_str(&format!(
                "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" rx=\"4\" stroke=\"{color}\" stroke-width=\"{sw:.1}\" {fill}/>"
            )),
            "ellipse" => body.push_str(&format!(
                "<ellipse cx=\"{:.1}\" cy=\"{:.1}\" rx=\"{:.1}\" ry=\"{:.1}\" stroke=\"{color}\" stroke-width=\"{sw:.1}\" {fill}/>",
                x + w / 2.0,
                y + h / 2.0,
                (w / 2.0).abs(),
                (h / 2.0).abs()
            )),
            "frame" => body.push_str(&format!(
                "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" rx=\"8\" fill=\"#f5f5f4\" fill-opacity=\"0.6\" stroke=\"{color}\" stroke-width=\"1.5\" stroke-dasharray=\"6 4\"/>"
            )),
            "line" | "arrow" => {
                let (x1, y1) = (num(&s["start"]["x"], x), num(&s["start"]["y"], y));
                let (x2, y2) = (num(&s["end"]["x"], x), num(&s["end"]["y"], y));
                body.push_str(&format!(
                    "<line x1=\"{x1:.1}\" y1=\"{y1:.1}\" x2=\"{x2:.1}\" y2=\"{y2:.1}\" stroke=\"{color}\" stroke-width=\"{sw:.1}\" stroke-linecap=\"round\"/>"
                ));
            }
            "draw" => {
                if let Some(pts) = s["points"].as_array() {
                    let mut d = String::new();
                    for (i, chunk) in pts.chunks(3).enumerate() {
                        if chunk.len() >= 2 {
                            let px = x + num(&chunk[0], 0.0);
                            let py = y + num(&chunk[1], 0.0);
                            d.push_str(&format!(
                                "{}{px:.1},{py:.1}",
                                if i == 0 { "M" } else { " L" }
                            ));
                        }
                    }
                    if !d.is_empty() {
                        body.push_str(&format!(
                            "<path d=\"{d}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{sw:.1}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>"
                        ));
                    }
                }
            }
            "text" | "note" => {
                let txt = s["text"].as_str().unwrap_or("");
                let fs = num(&s["fontSize"], if t == "note" { 14.0 } else { 20.0 });
                if t == "note" {
                    body.push_str(&format!(
                        "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" rx=\"6\" fill=\"#fef08a\" stroke=\"#eab308\" stroke-width=\"1\"/>"
                    ));
                }
                if !txt.trim().is_empty() {
                    let line = xml_escape(&truncate(txt.lines().next().unwrap_or(""), 48));
                    let tx_pos = if t == "note" { x + 12.0 } else { x };
                    let ty_pos = if t == "note" { y + 24.0 } else { y + fs };
                    let text_fill = if t == "note" { "#171717" } else { &color };
                    body.push_str(&format!(
                        "<text x=\"{tx_pos:.1}\" y=\"{ty_pos:.1}\" font-family=\"Inter, system-ui, sans-serif\" font-size=\"{fs:.1}\" fill=\"{text_fill}\">{line}</text>"
                    ));
                }
            }
            _ => {}
        }
    }
    Some(format!(
        "<rect width=\"{W}\" height=\"{PREVIEW_H}\" fill=\"#fafaf9\"/><g transform=\"translate({tx:.2} {ty:.2}) scale({scale:.4})\">{body}</g>"
    ))
}

fn note_art(id: Uuid) -> (u32, &'static str) {
    let mut h: u32 = 7;
    for b in id.to_string().bytes() {
        h = h.wrapping_mul(31).wrapping_add(b as u32);
    }
    let hue = h % 360;
    // Lucide-style 24x24 icon inner paths matching apps/web/src/noteArt.ts
    const ICONS: [&str; 8] = [
        // FileText
        r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/>"#,
        // Notebook
        r#"<path d="M2 6h4"/><path d="M2 10h4"/><path d="M2 14h4"/><path d="M2 18h4"/><rect width="16" height="20" x="4" y="2" rx="2"/><path d="M16 2v20"/>"#,
        // Lightbulb
        r#"<path d="M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5"/><path d="M9 18h6"/><path d="M10 22h4"/>"#,
        // BookOpen
        r#"<path d="M12 7v14"/><path d="M3 18a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h5a4 4 0 0 1 4 4 4 4 0 0 1 4-4h5a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1h-6a3 3 0 0 0-3 3 3 3 0 0 0-3-3z"/>"#,
        // PenTool
        r#"<path d="M15.707 21.293a1 1 0 0 1-1.414 0l-1.586-1.586a1 1 0 0 1 0-1.414l5.586-5.586a1 1 0 0 1 1.414 0l1.586 1.586a1 1 0 0 1 0 1.414z"/><path d="m18 13-1.375-6.874a1 1 0 0 0-.746-.776L3.235 2.028a1 1 0 0 0-1.207 1.207L5.35 15.879a1 1 0 0 0 .776.746L13 18"/><path d="m2.3 2.3 7.286 7.286"/><circle cx="11" cy="11" r="2"/>"#,
        // Shapes
        r#"<path d="M8.3 10a.7.7 0 0 1-.626-1.079L11.4 3a.7.7 0 0 1 1.198-.043L16.3 8.9a.7.7 0 0 1-.572 1.1Z"/><rect x="3" y="14" width="7" height="7" rx="1"/><circle cx="17.5" cy="17.5" r="3.5"/>"#,
        // Sigma
        r#"<path d="M18 7V5a1 1 0 0 0-1-1H6.5a.5.5 0 0 0-.4.8l4.5 6a2 2 0 0 1 0 2.4l-4.5 6a.5.5 0 0 0 .4.8H17a1 1 0 0 0 1-1v-2"/>"#,
        // Brain
        r#"<path d="M12 5a3 3 0 1 0-5.997.125 4 4 0 0 0-2.526 5.77 4 4 0 0 0 .556 6.588A4 4 0 1 0 12 18Z"/><path d="M12 5a3 3 0 1 1 5.997.125 4 4 0 0 1 2.526 5.77 4 4 0 0 1-.556 6.588A4 4 0 1 1 12 18Z"/>"#,
    ];
    (hue, ICONS[((h >> 9) as usize) % ICONS.len()])
}

fn render_card_svg(
    doc_id: Uuid,
    title: &str,
    description: &str,
    author: &str,
    preview: Preview,
) -> String {
    let preview_svg = match preview {
        Preview::Canvas(inner) => inner,
        Preview::Image { mime, data_b64 } => format!(
            "<rect width=\"{W}\" height=\"{PREVIEW_H}\" fill=\"#fafaf9\"/><image href=\"data:{mime};base64,{data_b64}\" x=\"0\" y=\"0\" width=\"{W}\" height=\"{PREVIEW_H}\" preserveAspectRatio=\"xMidYMid slice\"/>"
        ),
        Preview::Fallback => {
            let (hue, icon) = note_art(doc_id);
            format!(
                "<rect width=\"{W}\" height=\"{PREVIEW_H}\" fill=\"hsl({hue} 70% 93%)\"/>\
                 <g transform=\"translate(540 150) scale(5)\" fill=\"none\" stroke=\"hsl({hue} 45% 38%)\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{icon}</g>"
            )
        }
    };

    let t = xml_escape(&truncate(
        if title.trim().is_empty() { "Untitled" } else { title.trim() },
        56,
    ));
    let d_raw = description.trim();
    let d_text = if d_raw.is_empty() {
        format!(
            "<text x=\"48\" y=\"545\" font-family=\"Inter, system-ui, sans-serif\" font-size=\"24\" fill=\"#a8a29e\" font-style=\"italic\">No description</text>"
        )
    } else {
        format!(
            "<text x=\"48\" y=\"545\" font-family=\"Inter, system-ui, sans-serif\" font-size=\"24\" fill=\"#57534e\">{}</text>",
            xml_escape(&truncate(d_raw, 88))
        )
    };
    let by = xml_escape(author);

    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{W}\" height=\"{H}\" viewBox=\"0 0 {W} {H}\">\
         <defs><clipPath id=\"preview-clip\"><rect x=\"0\" y=\"0\" width=\"{W}\" height=\"{PREVIEW_H}\"/></clipPath></defs>\
         <rect width=\"{W}\" height=\"{H}\" fill=\"#ffffff\"/>\
         <g clip-path=\"url(#preview-clip)\">{preview_svg}</g>\
         <line x1=\"0\" y1=\"{PREVIEW_H}\" x2=\"{W}\" y2=\"{PREVIEW_H}\" stroke=\"#e7e5e4\" stroke-width=\"2\"/>\
         <text x=\"48\" y=\"492\" font-family=\"Inter, system-ui, sans-serif\" font-size=\"40\" font-weight=\"500\" fill=\"#1c1917\">{t}</text>\
         {d_text}\
         <text x=\"48\" y=\"594\" font-family=\"Inter, system-ui, sans-serif\" font-size=\"20\" fill=\"#78716c\">@{by} · opennotes</text>\
         </svg>"
    )
}

fn truncate(s: &str, max_chars: usize) -> String {
    let one_line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = one_line.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use yrs::{MapPrelim, XmlElementPrelim};

    #[test]
    fn fallback_card_renders_title_description_and_icon() {
        let id = Uuid::nil();
        let svg = render_card_svg(id, "Box Geometry", "Volumes & nets", "alice", Preview::Fallback);
        assert!(svg.contains("Box Geometry"));
        assert!(svg.contains("Volumes &amp; nets"));
        assert!(svg.contains("@alice · opennotes"));
        assert!(svg.contains("hsl("));
    }

    #[test]
    fn canvas_preview_renders_shapes() {
        let doc = Doc::new();
        let frag = doc.get_or_insert_xml_fragment("default");
        let canvases = doc.get_or_insert_map("canvases");
        let cid = "c1";
        {
            let mut txn = doc.transact_mut();
            let el = frag.push_back(&mut txn, XmlElementPrelim::empty("canvasBlock"));
            el.insert_attribute(&mut txn, "canvasId", cid);
            let shapes = canvases.insert(&mut txn, cid, MapPrelim::default());
            let rect = shapes.insert(&mut txn, "s1", MapPrelim::default());
            rect.insert(&mut txn, "type", "rect");
            rect.insert(&mut txn, "x", 10.0);
            rect.insert(&mut txn, "y", 20.0);
            rect.insert(&mut txn, "w", 120.0);
            rect.insert(&mut txn, "h", 80.0);
            rect.insert(&mut txn, "color", "#2563eb");
        }
        assert!(matches!(find_first_visual(&doc), Some(FoundBlock::Canvas(_))));
        let svg = render_canvas(&doc, cid).expect("canvas svg");
        assert!(svg.contains("<rect"));
        assert!(svg.contains("#2563eb"));
    }
}
