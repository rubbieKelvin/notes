//! Pure-Rust PDF 1.4 generator for exporting notes without external binaries.
use crate::text;
use yrs::Doc;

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

struct PdfBuilder {
    pages: Vec<String>,
    cur: String,
    y: f32,
}

impl PdfBuilder {
    fn new() -> Self {
        Self {
            pages: Vec::new(),
            cur: String::new(),
            y: PAGE_H - MARGIN_TOP,
        }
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

    fn draw_rule(&mut self, y: f32, x1: f32, x2: f32, width: f32, rgb: (f32, f32, f32)) {
        self.cur.push_str(&format!(
            "q {:.2} w {:.3} {:.3} {:.3} RG {:.1} {:.1} m {:.1} {:.1} l S Q\n",
            width, rgb.0, rgb.1, rgb.2, x1, y, x2, y
        ));
    }

    fn draw_rect(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: (f32, f32, f32)) {
        self.cur.push_str(&format!(
            "q {:.3} {:.3} {:.3} rg {:.1} {:.1} {:.1} {:.1} re f Q\n",
            rgb.0, rgb.1, rgb.2, x, y, w, h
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

        // Object layout:
        // 1: Catalog
        // 2: Pages
        // 3: Font F1 (Helvetica)
        // 4: Font F2 (Helvetica-Bold)
        // 5: Font F3 (Courier)
        // 6..: Page + Content pairs
        let mut objects: Vec<Vec<u8>> = Vec::new();
        let mut page_ids = Vec::with_capacity(total_pages);
        for i in 0..total_pages {
            page_ids.push(6 + i * 2);
        }

        let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
        objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
        objects.push(format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), total_pages).into_bytes());
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>".to_vec());

        for (i, content) in self.pages.iter().enumerate() {
            let page_id = 6 + i * 2;
            let content_id = page_id + 1;
            let page_obj = format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W:.0} {PAGE_H:.0}] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents {content_id} 0 R >>"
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

/// Renders a `yrs::Doc` into a multi-page A4 PDF document.
pub fn render(doc: &Doc) -> Vec<u8> {
    let (_, md) = text::export_markdown(doc);
    let mut pdf = PdfBuilder::new();
    let ink = (0.09, 0.09, 0.09);
    let muted = (0.38, 0.38, 0.37);

    let lines: Vec<&str> = md.lines().collect();
    let mut i = 0;
    let mut first_h1 = true;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() {
            pdf.y -= 4.0;
            i += 1;
            continue;
        }

        if trimmed == "---" {
            pdf.ensure_space(14.0);
            pdf.draw_rule(pdf.y + 4.0, MARGIN_X, PAGE_W - MARGIN_X, 0.6, (0.85, 0.85, 0.84));
            pdf.y -= 12.0;
            i += 1;
            continue;
        }

        if trimmed.starts_with("```") {
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                for wrapped in wrap_text(lines[i], CONTENT_W - 16.0, Font::Mono, 9.0) {
                    code_lines.push(wrapped);
                }
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            if !code_lines.is_empty() {
                let leading = 13.0;
                let block_h = code_lines.len() as f32 * leading + 12.0;
                pdf.ensure_space(block_h.min(120.0));
                let start_y = pdf.y + 8.0;
                let box_h = (code_lines.len() as f32 * leading + 10.0).min(start_y - MARGIN_BOTTOM);
                pdf.draw_rect(MARGIN_X, start_y - box_h, CONTENT_W, box_h, (0.96, 0.96, 0.95));
                for cl in code_lines {
                    pdf.draw_line(MARGIN_X + 8.0, &cl, Font::Mono, 9.0, leading, ink);
                }
                pdf.y -= 8.0;
            }
            continue;
        }

        if let Some(h1) = trimmed.strip_prefix("# ") {
            if !first_h1 {
                pdf.y -= 8.0;
            }
            pdf.write_wrapped(MARGIN_X, CONTENT_W, h1.trim(), Font::Bold, 20.0, 25.0, ink);
            if first_h1 {
                pdf.draw_rule(pdf.y + 4.0, MARGIN_X, PAGE_W - MARGIN_X, 0.75, (0.88, 0.88, 0.87));
                pdf.y -= 10.0;
                first_h1 = false;
            }
            i += 1;
            continue;
        }
        if let Some(h2) = trimmed.strip_prefix("## ") {
            pdf.y -= 8.0;
            pdf.write_wrapped(MARGIN_X, CONTENT_W, h2.trim(), Font::Bold, 14.5, 19.0, ink);
            pdf.y -= 2.0;
            i += 1;
            continue;
        }
        if let Some(h3) = trimmed.strip_prefix("### ") {
            pdf.y -= 6.0;
            pdf.write_wrapped(MARGIN_X, CONTENT_W, h3.trim(), Font::Bold, 12.0, 16.0, ink);
            pdf.y -= 1.0;
            i += 1;
            continue;
        }
        if let Some(bq) = trimmed.strip_prefix("> ") {
            let start_y = pdf.y + 8.0;
            pdf.write_wrapped(MARGIN_X + 12.0, CONTENT_W - 14.0, bq, Font::Regular, 10.5, 15.0, muted);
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
            i += 1;
            continue;
        }
        if let Some(item) = trimmed.strip_prefix("- ") {
            let (bullet, body) = if let Some(b) = item.strip_prefix("[x] ") {
                ("[x]", b)
            } else if let Some(b) = item.strip_prefix("[ ] ") {
                ("[ ]", b)
            } else {
                ("*", item)
            };
            let wrapped = wrap_text(body, CONTENT_W - 18.0, Font::Regular, 10.5);
            for (idx, wline) in wrapped.into_iter().enumerate() {
                if idx == 0 {
                    pdf.ensure_space(15.0);
                    let y_before = pdf.y;
                    pdf.draw_line(MARGIN_X + 2.0, bullet, Font::Regular, 10.5, 15.0, muted);
                    pdf.y = y_before;
                }
                pdf.draw_line(MARGIN_X + 18.0, &wline, Font::Regular, 10.5, 15.0, ink);
            }
            i += 1;
            continue;
        }

        pdf.write_wrapped(MARGIN_X, CONTENT_W, trimmed, Font::Regular, 10.5, 15.0, ink);
        i += 1;
    }

    pdf.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use yrs::{Transact, XmlElementPrelim, XmlFragment, XmlTextPrelim};

    #[test]
    fn renders_valid_pdf_for_note() {
        let mut doc = Doc::new();
        text::import_markdown(
            &mut doc,
            Some("Sample PDF"),
            "Hello world.\n\n- Item one\n- Item two\n\n```rs\nlet x = 1;\n```",
        );
        let bytes = render(&doc);
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.starts_with("%PDF-1.4\n"));
        assert!(s.contains("/Type /Page"));
        assert!(s.contains("(Sample PDF) Tj"));
        assert!(s.ends_with("%%EOF\n"));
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
