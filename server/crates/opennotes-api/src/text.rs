//! Serializes a y-prosemirror document (TipTap schema) into compact, agent-readable text for MCP.
use std::collections::HashMap;
use serde_json::Value;
use yrs::{
    Any, Array, Doc, Map, MapRef, Out, ReadTxn, Text, Transact, TransactionMut, Xml,
    types::Attrs,
    types::text::YChange,
    types::xml::{XmlElementPrelim, XmlFragment, XmlFragmentRef, XmlOut, XmlTextPrelim},
};

/// The note's tabs in order, as (id, title). A note that never had tabs is empty.
pub fn tab_list(doc: &Doc) -> Vec<(String, String)> {
    let list: Vec<(String, String)> = {
        let arr = doc.get_or_insert_array("tabs");
        let txn = doc.transact();
        arr.iter(&txn)
            .filter_map(|v| match v {
                Out::YMap(m) => {
                    let get = |k: &str| match m.get(&txn, k) {
                        Some(Out::Any(Any::String(s))) => s.to_string(),
                        _ => String::new(),
                    };
                    Some((get("id"), get("title")))
                }
                _ => None,
            })
            .collect()
    };
    let mut seen = Vec::new();
    list.into_iter()
        .filter(|(id, _)| {
            !id.is_empty() && !seen.contains(id) && {
                seen.push(id.clone());
                true
            }
        }) // two clients may add the same tab
        .collect()
}

/// The note's tabs in order, as (title, content). The first tab of a note keeps the original "default" fragment;
/// others live in "tab:<id>". A note that never had tabs is one untitled tab.
pub fn tabs(doc: &Doc) -> Vec<(String, XmlFragmentRef)> {
    let list = tab_list(doc);
    if list.is_empty() {
        return vec![(String::new(), doc.get_or_insert_xml_fragment("default"))];
    }
    list.into_iter()
        .map(|(id, title)| {
            (
                title,
                doc.get_or_insert_xml_fragment(if id == "default" {
                    "default".to_string()
                } else {
                    format!("tab:{id}")
                }),
            )
        })
        .collect()
}

/// A trimmed string from the document's `meta` map (title, description), or "".
pub fn meta(doc: &Doc, key: &str) -> String {
    let meta = doc.get_or_insert_map("meta");
    let txn = doc.transact();
    match meta.get(&txn, key) {
        Some(Out::Any(Any::String(s))) => s.trim().to_string(),
        _ => String::new(),
    }
}

/// Returns (title, text).
pub fn serialize(doc: &Doc) -> (String, String) {
    let title = meta(doc, "title");
    let tabs = tabs(doc);
    let canvases = doc.get_or_insert_map("canvases");
    let txn = doc.transact();
    let mut out = String::new();
    for (name, frag) in &tabs {
        if tabs.len() > 1 {
            out.push_str(&format!(
                "[Tab: {}]\n\n",
                if name.trim().is_empty() {
                    "Untitled"
                } else {
                    name.trim()
                }
            ));
        }
        for child in frag.children(&txn) {
            node(&txn, &canvases, child, &mut out);
        }
    }
    (title, out.trim().to_string())
}

/// Exports a note as standard Markdown, returning `(title, markdown)`.
pub fn export_markdown(doc: &Doc) -> (String, String) {
    let title = meta(doc, "title");
    let tabs = tabs(doc);
    let canvases = doc.get_or_insert_map("canvases");
    let txn = doc.transact();
    let mut out = String::new();
    if !title.is_empty() {
        out.push_str(&format!("# {title}\n\n"));
    }
    for (name, frag) in &tabs {
        if tabs.len() > 1 {
            let label = if name.trim().is_empty() {
                "Untitled"
            } else {
                name.trim()
            };
            out.push_str(&format!("## {label}\n\n"));
        }
        for child in frag.children(&txn) {
            md_node(&txn, &canvases, child, &mut out);
        }
    }
    (title, out.trim().to_string())
}

fn md_node<T: ReadTxn>(txn: &T, canvases: &MapRef, n: XmlOut, out: &mut String) {
    match n {
        XmlOut::Text(t) => {
            for d in t.diff(txn, YChange::identity) {
                let Out::Any(Any::String(s)) = &d.insert else {
                    continue;
                };
                let attrs = d.attributes.as_ref();
                let has = |k: &str| attrs.is_some_and(|a| a.contains_key(k));
                let link_href = attrs
                    .and_then(|a| a.get("link"))
                    .and_then(|v| match to_json(Some(Out::Any(v.clone()))) {
                        Value::Object(m) => m.get("href").and_then(|h| h.as_str()).map(String::from),
                        _ => None,
                    });
                let mut text = s.to_string();
                if has("code") {
                    text = format!("`{text}`");
                }
                if has("bold") {
                    text = format!("**{text}**");
                }
                if has("italic") {
                    text = format!("*{text}*");
                }
                if has("strike") {
                    text = format!("~~{text}~~");
                }
                if let Some(href) = link_href.filter(|h| !h.is_empty()) {
                    text = format!("[{text}]({href})");
                }
                out.push_str(&text);
            }
        }
        XmlOut::Fragment(f) => f.children(txn).for_each(|c| md_node(txn, canvases, c, out)),
        XmlOut::Element(e) => {
            let attr = |k: &str| to_json(e.get_attribute(txn, k));
            let children =
                |out: &mut String| e.children(txn).for_each(|c| md_node(txn, canvases, c, out));
            match e.tag().as_ref() {
                "codeBlock" => {
                    let lang = str_attr(&attr("language"));
                    out.push_str(&format!("```{lang}\n"));
                    children(out);
                    out.push_str("\n```\n\n");
                }
                "orderedList" => {
                    for (idx, child) in e.children(txn).enumerate() {
                        if let XmlOut::Element(li) = child {
                            let mut inner = String::new();
                            li.children(txn)
                                .for_each(|c| md_node(txn, canvases, c, &mut inner));
                            out.push_str(&format!("{}. {}\n", idx + 1, inner.trim()));
                        }
                    }
                    out.push('\n');
                }
                "table" => {
                    let mut rows: Vec<Vec<String>> = Vec::new();
                    for row in e.children(txn) {
                        let XmlOut::Element(tr) = row else { continue };
                        let mut cells = Vec::new();
                        for cell in tr.children(txn) {
                            let XmlOut::Element(td) = cell else { continue };
                            let mut inner = String::new();
                            td.children(txn)
                                .for_each(|c| md_node(txn, canvases, c, &mut inner));
                            cells.push(inner.trim().replace('\n', " "));
                        }
                        if !cells.is_empty() {
                            rows.push(cells);
                        }
                    }
                    if let Some(head) = rows.first() {
                        out.push_str(&format!("| {} |\n", head.join(" | ")));
                        out.push_str(&format!(
                            "| {} |\n",
                            head.iter().map(|_| "---").collect::<Vec<_>>().join(" | ")
                        ));
                        for r in rows.iter().skip(1) {
                            out.push_str(&format!("| {} |\n", r.join(" | ")));
                        }
                        out.push('\n');
                    }
                }
                "heading" | "paragraph" | "blockquote" | "bulletList" | "taskList"
                | "listItem" | "taskItem" | "inlineMath" | "blockMath" | "hardBreak"
                | "noteRef" | "aiMarker" | "horizontalRule" | "mermaid" | "aiSource" | "callout" | "clip"
                | "runbook" | "canvasBlock" | "fileBlock" | "checkin" => {
                    // Reuse existing block serializer, delegating inline children via md_node for rich formatting
                    match e.tag().as_ref() {
                        "heading" => {
                            let level = attr("level").as_u64().unwrap_or(1).clamp(1, 6) as usize;
                            out.push_str(&format!("{} ", "#".repeat(level)));
                            children(out);
                            out.push_str("\n\n");
                        }
                        "paragraph" => {
                            children(out);
                            out.push_str("\n\n");
                        }
                        "blockquote" => {
                            let mut inner = String::new();
                            children(&mut inner);
                            for line in inner.trim().lines() {
                                out.push_str(&format!("> {line}\n"));
                            }
                            out.push('\n');
                        }
                        "bulletList" | "taskList" => {
                            children(out);
                            out.push('\n');
                        }
                        "listItem" | "taskItem" => {
                            out.push_str(match attr("checked") {
                                Value::Bool(true) => "- [x] ",
                                Value::Bool(false) => "- [ ] ",
                                _ => "- ",
                            });
                            let mut inner = String::new();
                            children(&mut inner);
                            out.push_str(inner.trim());
                            out.push('\n');
                        }
                        _ => node(txn, canvases, XmlOut::Element(e), out),
                    }
                }
                _ => children(out),
            }
        }
    }
}

/// Imports Markdown into a fresh `yrs::Doc` (setting `meta.title` and populating the `default` fragment).
/// Returns the resolved document title.
pub fn import_markdown(doc: &mut Doc, explicit_title: Option<&str>, md: &str) -> String {
    let frag = doc.get_or_insert_xml_fragment("default");
    let meta = doc.get_or_insert_map("meta");
    let mut txn = doc.transact_mut();

    let normalized = md.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let mut i = 0;

    // Derive title from explicit_title, or first `# H1` if present, else "Untitled".
    let mut resolved_title = explicit_title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(200).collect::<String>());

    if resolved_title.is_none() {
        for &line in &lines {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(h1) = trimmed.strip_prefix("# ") {
                let t = h1.trim().chars().take(200).collect::<String>();
                if !t.is_empty() {
                    resolved_title = Some(t);
                }
            }
            break;
        }
    }

    let final_title = resolved_title.unwrap_or_else(|| "Untitled".to_string());
    meta.insert(&mut txn, "title", final_title.as_str());

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Fenced code block (```lang ... ```)
        if let Some(fence_rest) = trimmed.strip_prefix("```") {
            let lang = fence_rest.trim();
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            let code = code_lines.join("\n");
            if lang.eq_ignore_ascii_case("mermaid") {
                let m = frag.push_back(&mut txn, XmlElementPrelim::empty("mermaid"));
                m.push_back(&mut txn, XmlTextPrelim::new(&code));
            } else {
                let cb = frag.push_back(&mut txn, XmlElementPrelim::empty("codeBlock"));
                if !lang.is_empty() {
                    cb.insert_attribute(&mut txn, "language", lang);
                }
                cb.push_back(&mut txn, XmlTextPrelim::new(&code));
            }
            continue;
        }

        // Block math ($$ ... $$)
        if let Some(after) = trimmed.strip_prefix("$$") {
            if let Some(inline_body) = after.strip_suffix("$$") {
                let m = frag.push_back(&mut txn, XmlElementPrelim::empty("blockMath"));
                m.insert_attribute(&mut txn, "latex", inline_body.trim());
                i += 1;
                continue;
            }
            i += 1;
            let mut math_lines = Vec::new();
            if !after.trim().is_empty() {
                math_lines.push(after.trim());
            }
            while i < lines.len() && !lines[i].trim().ends_with("$$") {
                math_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                let last = lines[i].trim().strip_suffix("$$").unwrap_or("").trim();
                if !last.is_empty() {
                    math_lines.push(last);
                }
                i += 1;
            }
            let m = frag.push_back(&mut txn, XmlElementPrelim::empty("blockMath"));
            m.insert_attribute(&mut txn, "latex", math_lines.join("\n").trim());
            continue;
        }

        // Horizontal rule
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            frag.push_back(&mut txn, XmlElementPrelim::empty("horizontalRule"));
            i += 1;
            continue;
        }

        // Headings (# .. ######)
        if let Some((level, text)) = parse_heading(trimmed) {
            let h = frag.push_back(&mut txn, XmlElementPrelim::empty("heading"));
            h.insert_attribute(&mut txn, "level", Any::from(level as f64));
            push_inline(&mut txn, &h, text);
            i += 1;
            continue;
        }

        // Blockquote (> ...)
        if trimmed.starts_with('>') {
            let bq = frag.push_back(&mut txn, XmlElementPrelim::empty("blockquote"));
            while i < lines.len() && lines[i].trim().starts_with('>') {
                let body = lines[i].trim().strip_prefix('>').unwrap_or("").trim_start();
                let p = bq.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
                push_inline(&mut txn, &p, body);
                i += 1;
            }
            continue;
        }

        // Task list (- [ ] / - [x])
        if parse_task_line(trimmed).is_some() {
            let list = frag.push_back(&mut txn, XmlElementPrelim::empty("taskList"));
            while i < lines.len() {
                let Some((checked, body)) = parse_task_line(lines[i].trim()) else {
                    break;
                };
                let item = list.push_back(&mut txn, XmlElementPrelim::empty("taskItem"));
                item.insert_attribute(&mut txn, "checked", Any::Bool(checked));
                let p = item.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
                push_inline(&mut txn, &p, body);
                i += 1;
            }
            continue;
        }

        // Bulleted list (- / * / +)
        if parse_bullet_line(trimmed).is_some() {
            let list = frag.push_back(&mut txn, XmlElementPrelim::empty("bulletList"));
            while i < lines.len() {
                let t = lines[i].trim();
                if parse_task_line(t).is_some() {
                    break;
                }
                let Some(body) = parse_bullet_line(t) else {
                    break;
                };
                let item = list.push_back(&mut txn, XmlElementPrelim::empty("listItem"));
                let p = item.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
                push_inline(&mut txn, &p, body);
                i += 1;
            }
            continue;
        }

        // Ordered list (1. ...)
        if parse_ordered_line(trimmed).is_some() {
            let list = frag.push_back(&mut txn, XmlElementPrelim::empty("orderedList"));
            while i < lines.len() {
                let Some(body) = parse_ordered_line(lines[i].trim()) else {
                    break;
                };
                let item = list.push_back(&mut txn, XmlElementPrelim::empty("listItem"));
                let p = item.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
                push_inline(&mut txn, &p, body);
                i += 1;
            }
            continue;
        }

        // Paragraph: collect contiguous plain lines until blank or next block starter
        let mut para_lines = Vec::new();
        while i < lines.len() {
            let cur = lines[i].trim();
            if cur.is_empty()
                || cur.starts_with("```")
                || cur.starts_with("$$")
                || cur == "---"
                || cur == "***"
                || cur == "___"
                || cur.starts_with('>')
                || parse_heading(cur).is_some()
                || parse_task_line(cur).is_some()
                || parse_bullet_line(cur).is_some()
                || parse_ordered_line(cur).is_some()
            {
                break;
            }
            para_lines.push(lines[i].trim());
            i += 1;
        }
        let p = frag.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
        push_inline(&mut txn, &p, &para_lines.join(" "));
    }

    final_title
}

fn parse_heading(line: &str) -> Option<(usize, &str)> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) && line.as_bytes().get(hashes) == Some(&b' ') {
        Some((hashes, line[hashes + 1..].trim()))
    } else {
        None
    }
}

fn parse_task_line(line: &str) -> Option<(bool, &str)> {
    let rest = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "))?;
    if let Some(body) = rest.strip_prefix("[ ] ") {
        Some((false, body))
    } else if let Some(body) = rest.strip_prefix("[x] ").or_else(|| rest.strip_prefix("[X] ")) {
        Some((true, body))
    } else {
        None
    }
}

fn parse_bullet_line(line: &str) -> Option<&str> {
    line.strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .or_else(|| line.strip_prefix("+ "))
}

fn parse_ordered_line(line: &str) -> Option<&str> {
    let digits = line.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && line.get(digits..digits + 2) == Some(". ") {
        Some(&line[digits + 2..])
    } else {
        None
    }
}

fn push_inline(txn: &mut TransactionMut<'_>, parent: &yrs::XmlElementRef, input: &str) {
    let text_ref = parent.push_back(txn, XmlTextPrelim::new(""));
    let mut rest = input;
    let empty_mark = || Any::Map(HashMap::new().into());
    let plain_attrs = || {
        Attrs::from([
            ("bold".into(), Any::Null),
            ("italic".into(), Any::Null),
            ("strike".into(), Any::Null),
            ("code".into(), Any::Null),
            ("link".into(), Any::Null),
        ])
    };
    let mark_attrs = |key: &str, val: Any| {
        let mut a = plain_attrs();
        a.insert(key.into(), val);
        a
    };

    while !rest.is_empty() {
        // Inline code: `...`
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                let pos = text_ref.len(txn);
                text_ref.insert_with_attributes(txn, pos, &after[..end], mark_attrs("code", empty_mark()));
                rest = &after[end + 1..];
                continue;
            }
        }
        // Bold: **...**
        if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = after.find("**") {
                let pos = text_ref.len(txn);
                text_ref.insert_with_attributes(txn, pos, &after[..end], mark_attrs("bold", empty_mark()));
                rest = &after[end + 2..];
                continue;
            }
        }
        // Strike: ~~...~~
        if let Some(after) = rest.strip_prefix("~~") {
            if let Some(end) = after.find("~~") {
                let pos = text_ref.len(txn);
                text_ref.insert_with_attributes(txn, pos, &after[..end], mark_attrs("strike", empty_mark()));
                rest = &after[end + 2..];
                continue;
            }
        }
        // Italic: *...*
        if let Some(after) = rest.strip_prefix('*') {
            if let Some(end) = after.find('*') {
                if end > 0 {
                    let pos = text_ref.len(txn);
                    text_ref.insert_with_attributes(txn, pos, &after[..end], mark_attrs("italic", empty_mark()));
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }
        // Link: [label](url)
        if let Some(after) = rest.strip_prefix('[') {
            if let Some(close_bracket) = after.find("](") {
                let after_paren = &after[close_bracket + 2..];
                if let Some(close_paren) = after_paren.find(')') {
                    let label = &after[..close_bracket];
                    let url = &after_paren[..close_paren];
                    let pos = text_ref.len(txn);
                    let link_attr =
                        Any::Map(HashMap::from([("href".into(), Any::from(url))]).into());
                    text_ref.insert_with_attributes(txn, pos, label, mark_attrs("link", link_attr));
                    rest = &after_paren[close_paren + 1..];
                    continue;
                }
            }
        }
        // Inline math: $...$
        if let Some(after) = rest.strip_prefix('$') {
            if let Some(end) = after.find('$') {
                if end > 0 && !after[..end].contains('\n') {
                    let m = parent.push_back(txn, XmlElementPrelim::empty("inlineMath"));
                    m.insert_attribute(txn, "latex", &after[..end]);
                    rest = &after[end + 1..];
                    if !rest.is_empty() {
                        push_inline(txn, parent, rest);
                    }
                    return;
                }
            }
        }

        // Consume up to the next potential delimiter (at least 1 char)
        let mut ch_iter = rest.char_indices();
        let (_, first_ch) = ch_iter.next().unwrap();
        let mut next_special = first_ch.len_utf8();
        for (idx, ch) in ch_iter {
            if matches!(ch, '`' | '*' | '~' | '[' | '$') {
                break;
            }
            next_special = idx + ch.len_utf8();
        }
        let pos = text_ref.len(txn);
        text_ref.insert_with_attributes(txn, pos, &rest[..next_special], plain_attrs());
        rest = &rest[next_special..];
    }
}

fn to_json(o: Option<Out>) -> Value {
    match o {
        Some(Out::Any(a)) => {
            let mut buf = String::new();
            a.to_json(&mut buf);
            serde_json::from_str(&buf).unwrap_or(Value::Null)
        }
        _ => Value::Null,
    }
}

fn str_attr(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

/// Text, LaTeX and sticky-note text from one canvas (`canvases[id]`, a map of shape maps), in z-order.
fn canvas_text<T: ReadTxn>(txn: &T, canvases: &MapRef, id: &str) -> Vec<String> {
    let Some(Out::YMap(shapes)) = canvases.get(txn, id) else {
        return Vec::new();
    };
    let mut found: Vec<(f64, String)> = shapes
        .iter(txn)
        .filter_map(|(_, v)| match v {
            Out::YMap(shape) => {
                let get = |k: &str| match shape.get(txn, k) {
                    Some(Out::Any(Any::String(s))) => s.trim().to_string(),
                    _ => String::new(),
                };
                let index = match shape.get(txn, "index") {
                    Some(Out::Any(Any::Number(yrs::Number::Float(n)))) => n,
                    Some(Out::Any(Any::Number(yrs::Number::Int(n)))) => n as f64,
                    _ => 0.0,
                };
                let (text, latex) = (get("text"), get("latex"));
                if !text.is_empty() {
                    Some((index, text))
                } else if !latex.is_empty() {
                    Some((index, format!("${latex}$")))
                } else {
                    None
                }
            }
            _ => None,
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, t)| t).collect()
}

/// Ids of the uploaded files a note shows: file blocks, and images on canvases that are still in the note.
pub fn file_ids(doc: &Doc) -> Vec<uuid::Uuid> {
    let tabs = tabs(doc);
    let canvases = doc.get_or_insert_map("canvases");
    let txn = doc.transact();
    let mut ids = Vec::new();
    for (_, frag) in &tabs {
        frag.children(&txn)
            .for_each(|c| collect_files(&txn, &canvases, c, &mut ids));
    }
    ids.sort();
    ids.dedup();
    ids
}

/// Characters written by people, characters in AI-Source blocks (still the agent's words), and canvas blocks.
/// Rewritten (`human_edited`) AI-Source blocks count as human. For the PRD §7 KPIs; never stores the text.
pub fn stats(doc: &Doc) -> (i32, i32, i32) {
    let tabs = tabs(doc);
    let txn = doc.transact();
    let mut st = (0, 0, 0);
    for (_, frag) in &tabs {
        frag.children(&txn)
            .for_each(|c| count(&txn, c, false, &mut st));
    }
    st
}

fn count<T: ReadTxn>(txn: &T, n: XmlOut, ai: bool, st: &mut (i32, i32, i32)) {
    match n {
        XmlOut::Text(t) => {
            let len = t
                .diff(txn, YChange::identity)
                .iter()
                .map(|d| match &d.insert {
                    Out::Any(Any::String(s)) => s.chars().count() as i32,
                    _ => 0,
                })
                .sum::<i32>();
            if ai { st.1 += len } else { st.0 += len }
        }
        XmlOut::Fragment(f) => f.children(txn).for_each(|c| count(txn, c, ai, st)),
        XmlOut::Element(e) => {
            let tag = e.tag();
            if tag.as_ref() == "canvasBlock" {
                st.2 += 1;
            }
            let ai = ai
                || (tag.as_ref() == "aiSource"
                    && to_json(e.get_attribute(txn, "provenance")) != "human_edited");
            e.children(txn).for_each(|c| count(txn, c, ai, st));
        }
    }
}

fn collect_files<T: ReadTxn>(txn: &T, canvases: &MapRef, n: XmlOut, ids: &mut Vec<uuid::Uuid>) {
    let XmlOut::Element(e) = n else { return };
    let attr = |k: &str| str_attr(&to_json(e.get_attribute(txn, k)));
    match e.tag().as_ref() {
        "fileBlock" => ids.extend(uuid::Uuid::parse_str(&attr("fileId")).ok()),
        "canvasBlock" => {
            if let Some(Out::YMap(shapes)) = canvases.get(txn, &attr("canvasId")) {
                for (_, shape) in shapes.iter(txn) {
                    let Out::YMap(shape) = shape else { continue };
                    let Some(Out::Any(Any::String(src))) = shape.get(txn, "src") else {
                        continue;
                    };
                    let id = src
                        .strip_prefix("/v1/files/")
                        .or_else(|| src.strip_prefix("/v1/assets/"));
                    ids.extend(id.and_then(|i| uuid::Uuid::parse_str(i).ok()));
                }
            }
        }
        _ => e
            .children(txn)
            .for_each(|c| collect_files(txn, canvases, c, ids)),
    }
}

fn node<T: ReadTxn>(txn: &T, canvases: &MapRef, n: XmlOut, out: &mut String) {
    match n {
        XmlOut::Text(t) => {
            for d in t.diff(txn, YChange::identity) {
                if let Out::Any(Any::String(s)) = &d.insert {
                    out.push_str(s);
                }
                let note = d
                    .attributes
                    .as_ref()
                    .and_then(|a| a.get("aiMargin"))
                    .map(|m| {
                        let mut buf = String::new();
                        m.to_json(&mut buf);
                        serde_json::from_str::<Value>(&buf)
                            .ok()
                            .map(|v| str_attr(&v["note"]))
                            .unwrap_or_default()
                    });
                if let Some(note) = note.filter(|n| !n.is_empty()) {
                    out.push_str(&format!(" [AI margin note: {note}]"));
                }
            }
        }
        XmlOut::Fragment(f) => f.children(txn).for_each(|c| node(txn, canvases, c, out)),
        XmlOut::Element(e) => {
            let attr = |k: &str| to_json(e.get_attribute(txn, k));
            let children =
                |out: &mut String| e.children(txn).for_each(|c| node(txn, canvases, c, out));
            match e.tag().as_ref() {
                "inlineMath" => out.push_str(&format!("${}$", str_attr(&attr("latex")))),
                "blockMath" => out.push_str(&format!("$${}$$\n\n", str_attr(&attr("latex")))),
                "hardBreak" => out.push('\n'),
                "noteRef" => out.push_str(&format!("[[{}]]", str_attr(&attr("title")))),
                "checkin" => {
                    let t = str_attr(&attr("title"));
                    out.push_str(&format!("[Check-in: {}]\n\n", if t.is_empty() { "My Check-in" } else { &t }));
                }
                "aiMarker" => {
                    let t = str_attr(&attr("title"));
                    out.push_str(&format!("[AI: {}]", if t.is_empty() { "AI Chat" } else { &t }));
                }
                "horizontalRule" => out.push_str("---\n\n"),
                "canvasBlock" => {
                    let texts = canvas_text(txn, canvases, &str_attr(&attr("canvasId")));
                    let title = str_attr(&attr("title"));
                    let label = if title.trim().is_empty() {
                        "Canvas".to_string()
                    } else {
                        format!("Canvas \"{}\"", title.trim())
                    };
                    out.push_str(&format!(
                        "[{label}: {}]\n\n",
                        if texts.is_empty() {
                            "drawing".into()
                        } else {
                            texts.join(" · ")
                        }
                    ));
                }
                "fileBlock" if !str_attr(&attr("fileId")).is_empty() => {
                    out.push_str(&format!(
                        "[File \"{}\" ({})]\n\n",
                        str_attr(&attr("name")),
                        str_attr(&attr("mime"))
                    ));
                }
                "heading" => {
                    let level = attr("level").as_u64().unwrap_or(1).clamp(1, 6) as usize;
                    out.push_str(&format!("{} ", "#".repeat(level)));
                    children(out);
                    out.push_str("\n\n");
                }
                "mermaid" => {
                    out.push_str("```mermaid\n");
                    children(out);
                    out.push_str("\n```\n\n");
                }
                "codeBlock" => {
                    out.push_str("```\n");
                    children(out);
                    out.push_str("\n```\n\n");
                }
                "listItem" | "taskItem" => {
                    out.push_str(match attr("checked") {
                        Value::Bool(true) => "- [x] ",
                        Value::Bool(false) => "- [ ] ",
                        _ => "- ",
                    });
                    let mut inner = String::new();
                    children(&mut inner);
                    out.push_str(inner.trim());
                    out.push('\n');
                }
                "bulletList" | "orderedList" | "taskList" => {
                    children(out);
                    out.push('\n');
                }
                "blockquote" => {
                    let mut inner = String::new();
                    children(&mut inner);
                    out.push_str(&format!("> {}\n\n", inner.trim()));
                }
                "aiSource" => {
                    let mut inner = String::new();
                    children(&mut inner);
                    let who = if attr("provenance") == "human_edited" {
                        "Rewritten from"
                    } else {
                        "AI-Source ·"
                    };
                    out.push_str(&format!(
                        "[{who} {}] {}\n\n",
                        str_attr(&attr("agent")),
                        inner.trim()
                    ));
                }
                "callout" => {
                    let mut inner = String::new();
                    children(&mut inner);
                    let label = match attr("kind").as_str() {
                        Some("fact") => "Verified fact",
                        Some("contradicts") => "Contradicts",
                        _ => "Hypothesis",
                    };
                    out.push_str(&format!("[{label}] {}\n\n", inner.trim()));
                }
                "clip" => {
                    let mut inner = String::new();
                    children(&mut inner);
                    out.push_str(&format!(
                        "[Clip ▶ {} {}–{}] \"{}\"\n\n",
                        str_attr(&attr("url")),
                        str_attr(&attr("start")),
                        str_attr(&attr("end")),
                        inner.trim()
                    ));
                }
                "runbook" => {
                    out.push_str(&format!(
                        "```{} (status: {})\n",
                        str_attr(&attr("lang")),
                        str_attr(&attr("status"))
                    ));
                    children(out);
                    out.push_str("\n```\n\n");
                }
                "paragraph" => {
                    children(out);
                    out.push_str("\n\n");
                }
                _ => children(out),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use yrs::{MapPrelim, XmlElementPrelim, XmlTextPrelim, types::Attrs};

    #[test]
    fn serializes_prose_marks_math_and_canvas() {
        let doc = Doc::new();
        let frag = doc.get_or_insert_xml_fragment("default");
        let meta = doc.get_or_insert_map("meta");
        let canvases = doc.get_or_insert_map("canvases");
        {
            let mut txn = doc.transact_mut();
            meta.insert(&mut txn, "title", "Box Geometry");

            let h = frag.push_back(&mut txn, XmlElementPrelim::empty("heading"));
            h.insert_attribute(&mut txn, "level", Any::from(2.0f64));
            h.push_back(&mut txn, XmlTextPrelim::new("Boxes"));

            let p = frag.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            let t = p.push_back(&mut txn, XmlTextPrelim::new("same size in "));
            let note = Any::Map(
                HashMap::from([
                    ("note".to_string(), Any::from("V = s³ for a cube")),
                    ("id".to_string(), Any::from("w1")),
                ])
                .into(),
            );
            t.insert_with_attributes(
                &mut txn,
                13,
                "height",
                Attrs::from([("aiMargin".into(), note)]),
            );
            t.insert_with_attributes(
                &mut txn,
                19,
                ".",
                Attrs::from([("aiMargin".into(), Any::Null)]),
            );

            let m = frag.push_back(&mut txn, XmlElementPrelim::empty("blockMath"));
            m.insert_attribute(&mut txn, "latex", "E=mc^2");

            let c = frag.push_back(&mut txn, XmlElementPrelim::empty("canvasBlock"));
            c.insert_attribute(&mut txn, "canvasId", "c1");
            c.insert_attribute(&mut txn, "title", "Cube");
            let shapes = canvases.insert(&mut txn, "c1", MapPrelim::default());
            for (id, index, key, value) in [
                ("b", 2.0, "latex", "A=6s^2"),
                ("a", 1.0, "text", "V=s³"),
                ("s", 0.5, "points", ""),
            ] {
                let shape = shapes.insert(&mut txn, id, MapPrelim::default());
                shape.insert(&mut txn, "index", index);
                shape.insert(&mut txn, key, value);
            }

            let shape = shapes.insert(&mut txn, "img", MapPrelim::default());
            shape.insert(
                &mut txn,
                "src",
                "/v1/assets/00000000-0000-0000-0000-000000000001",
            );
            let f = frag.push_back(&mut txn, XmlElementPrelim::empty("fileBlock"));
            f.insert_attribute(&mut txn, "fileId", "00000000-0000-0000-0000-000000000002");
            f.insert_attribute(&mut txn, "name", "data.csv");
            f.insert_attribute(&mut txn, "mime", "application/octet-stream");
            // a canvas no longer in the note doesn't count
            let gone = canvases.insert(&mut txn, "c2", MapPrelim::default());
            let shape = gone.insert(&mut txn, "img", MapPrelim::default());
            shape.insert(
                &mut txn,
                "src",
                "/v1/files/00000000-0000-0000-0000-000000000003",
            );

            let k = frag.push_back(&mut txn, XmlElementPrelim::empty("callout"));
            k.insert_attribute(&mut txn, "kind", "contradicts");
            let kp = k.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            kp.push_back(&mut txn, XmlTextPrelim::new("Boxes vary."));
        }
        let (title, text) = serialize(&doc);
        assert_eq!(title, "Box Geometry");
        let ids: Vec<String> = file_ids(&doc).iter().map(|i| i.to_string()).collect();
        assert_eq!(
            ids,
            [
                "00000000-0000-0000-0000-000000000001",
                "00000000-0000-0000-0000-000000000002"
            ]
        );
        // canvas text and margin notes aren't prose: "Boxes" + "same size in height." + "Boxes vary."
        assert_eq!(stats(&doc), (36, 0, 1));
        assert_eq!(
            text,
            "## Boxes\n\nsame size in height [AI margin note: V = s³ for a cube].\n\n$$E=mc^2$$\n\n[Canvas \"Cube\": V=s³ · $A=6s^2$]\n\n[File \"data.csv\" (application/octet-stream)]\n\n[Contradicts] Boxes vary."
        );
    }

    #[test]
    fn stats_split_ai_source_by_provenance() {
        let doc = Doc::new();
        let frag = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            let p = frag.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            p.push_back(&mut txn, XmlTextPrelim::new("mine"));
            for (prov, text) in [("ai_agent", "agent says"), ("human_edited", "rewritten")] {
                let a = frag.push_back(&mut txn, XmlElementPrelim::empty("aiSource"));
                a.insert_attribute(&mut txn, "provenance", prov);
                let ap = a.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
                ap.push_back(&mut txn, XmlTextPrelim::new(text));
            }
        }
        assert_eq!(stats(&doc), (4 + 9, 10, 0));
    }

    #[test]
    fn tabs_each_get_a_heading_and_their_files_count() {
        let doc = Doc::new();
        let tabs = doc.get_or_insert_array("tabs");
        let first = doc.get_or_insert_xml_fragment("default");
        let second = doc.get_or_insert_xml_fragment("tab:t2");
        {
            let mut txn = doc.transact_mut();
            for (id, title) in [("default", "Overview"), ("t2", "Budget"), ("t2", "Budget")] {
                let m = tabs.push_back(&mut txn, MapPrelim::default());
                m.insert(&mut txn, "id", id);
                m.insert(&mut txn, "title", title);
            }
            let p = first.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            p.push_back(&mut txn, XmlTextPrelim::new("See "));
            let r = p.push_back(&mut txn, XmlElementPrelim::empty("noteRef"));
            r.insert_attribute(&mut txn, "title", "Q3 plan");
            let p = second.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            p.push_back(&mut txn, XmlTextPrelim::new("$40k"));
            let f = second.push_back(&mut txn, XmlElementPrelim::empty("fileBlock"));
            f.insert_attribute(&mut txn, "fileId", "00000000-0000-0000-0000-000000000009");
        }
        assert_eq!(
            serialize(&doc).1,
            "[Tab: Overview]\n\nSee [[Q3 plan]]\n\n[Tab: Budget]\n\n$40k\n\n[File \"\" ()]"
        );
        assert_eq!(file_ids(&doc).len(), 1);
    }

    #[test]
    fn imports_and_exports_markdown_roundtrip() {
        let md = "# My Note\n\nHello **world** and `code` with [link](https://example.com) and $x^2$.\n\n- [x] Done\n- [ ] Todo\n\n```rust\nfn main() {}\n```\n\n$$E=mc^2$$";
        let mut doc = Doc::new();
        let title = import_markdown(&mut doc, None, md);
        assert_eq!(title, "My Note");
        let (exported_title, exported_md) = export_markdown(&doc);
        assert_eq!(exported_title, "My Note");
        assert!(exported_md.contains("# My Note"));
        assert!(exported_md.contains("**world**"));
        assert!(exported_md.contains("`code`"));
        assert!(exported_md.contains("[link](https://example.com)"));
        assert!(exported_md.contains("$x^2$"));
        assert!(exported_md.contains("- [x] Done"));
        assert!(exported_md.contains("- [ ] Todo"));
        assert!(exported_md.contains("```rust\nfn main() {}\n```"));
        assert!(exported_md.contains("$$E=mc^2$$"));
    }
}
