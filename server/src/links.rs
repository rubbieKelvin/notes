//! Fetches Open Graph / HTML metadata for external links (for bookmarks and plain-link hover cards).
use crate::{AppError, AppState, Res, ai::is_public_ip, auth::User};
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const MAX_HTML_BYTES: usize = 512 * 1024;

#[derive(Deserialize)]
pub struct PreviewQuery {
    url: String,
}

#[derive(Serialize, Default, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkPreview {
    pub url: String,
    pub title: String,
    pub description: String,
    pub image: String,
    pub site_name: String,
    pub icon: String,
}

fn bad(msg: &str) -> AppError {
    AppError::new(StatusCode::BAD_REQUEST, msg.to_string())
}

async fn validate_public_url(raw: &str) -> Res<reqwest::Url> {
    let url = reqwest::Url::parse(raw.trim()).map_err(|_| bad("enter a valid http(s) URL"))?;
    if !matches!(url.scheme(), "https" | "http") || !url.username().is_empty() || url.password().is_some() {
        return Err(bad("URL must be http(s) without credentials"));
    }
    let host = url.host_str().ok_or_else(|| bad("URL needs a host"))?;
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<_> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| bad("couldn't resolve that host"))?
        .collect();
    if addrs.is_empty() || !addrs.iter().all(|a| is_public_ip(a.ip())) {
        return Err(bad("URL must point at a public host"));
    }
    Ok(url)
}

/// GET /v1/links/preview?url=…
pub async fn preview(
    State(s): State<AppState>,
    _user: User,
    Query(q): Query<PreviewQuery>,
) -> Res<Json<LinkPreview>> {
    let url = validate_public_url(&q.url).await?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap_or_else(|_| s.http.clone());

    let mut resp = client
        .get(url.clone())
        .header(reqwest::header::USER_AGENT, "opennotes-link-preview/1.0")
        .header(reqwest::header::ACCEPT, "text/html,application/xhtml+xml")
        .send()
        .await
        .map_err(|_| AppError::new(StatusCode::BAD_GATEWAY, "couldn't fetch link"))?;

    if !resp.status().is_success() {
        return Ok(Json(LinkPreview {
            url: url.to_string(),
            site_name: url.host_str().unwrap_or_default().to_string(),
            ..Default::default()
        }));
    }

    let ctype = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !ctype.is_empty() && !ctype.contains("html") && !ctype.contains("xml") {
        return Ok(Json(LinkPreview {
            url: url.to_string(),
            site_name: url.host_str().unwrap_or_default().to_string(),
            ..Default::default()
        }));
    }

    let mut buf = Vec::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        let take = (MAX_HTML_BYTES - buf.len()).min(chunk.len());
        buf.extend_from_slice(&chunk[..take]);
        if buf.len() >= MAX_HTML_BYTES {
            break;
        }
    }
    let html = String::from_utf8_lossy(&buf);
    Ok(Json(parse_html(&url, &html)))
}

fn resolve_url(base: &reqwest::Url, raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    base.join(trimmed)
        .ok()
        .filter(|u| matches!(u.scheme(), "https" | "http"))
        .map(|u| u.to_string())
        .unwrap_or_default()
}

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn attr_value(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    for quote in ['"', '\''] {
        let needle = format!("{name}={quote}");
        if let Some(start) = lower.find(&needle) {
            let val_start = start + needle.len();
            if let Some(end) = tag[val_start..].find(quote) {
                return Some(decode_entities(&tag[val_start..val_start + end]));
            }
        }
    }
    None
}

fn extract_tag_text(html: &str, lower: &str, open: &str, close: &str) -> String {
    let Some(s) = lower.find(open) else {
        return String::new();
    };
    let Some(gt) = lower[s..].find('>') else {
        return String::new();
    };
    let body_start = s + gt + 1;
    let Some(end) = lower[body_start..].find(close) else {
        return String::new();
    };
    decode_entities(&html[body_start..body_start + end])
}

pub fn parse_html(base: &reqwest::Url, html: &str) -> LinkPreview {
    let lower = html.to_ascii_lowercase();
    let head_end = lower.find("</head>").unwrap_or(html.len().min(64 * 1024));
    let head = &html[..head_end];
    let head_lower = &lower[..head_end];

    let mut og_title = String::new();
    let mut og_desc = String::new();
    let mut meta_desc = String::new();
    let mut og_image = String::new();
    let mut twitter_image = String::new();
    let mut site_name = String::new();
    let mut icon = String::new();

    let mut pos = 0;
    while let Some(rel) = head_lower[pos..].find('<') {
        let start = pos + rel;
        let Some(end_rel) = head[start..].find('>') else {
            break;
        };
        let tag = &head[start..start + end_rel + 1];
        let tag_lower = &head_lower[start..start + end_rel + 1];
        if tag_lower.starts_with("<meta") {
            let key = attr_value(tag, "property")
                .or_else(|| attr_value(tag, "name"))
                .unwrap_or_default()
                .to_ascii_lowercase();
            let content = attr_value(tag, "content").unwrap_or_default();
            if !content.is_empty() {
                match key.as_str() {
                    "og:title" | "twitter:title" if og_title.is_empty() => og_title = content,
                    "og:description" if og_desc.is_empty() => og_desc = content,
                    "description" | "twitter:description" if meta_desc.is_empty() => {
                        meta_desc = content
                    }
                    "og:image" | "og:image:secure_url" if og_image.is_empty() => {
                        og_image = resolve_url(base, &content)
                    }
                    "twitter:image" | "twitter:image:src" if twitter_image.is_empty() => {
                        twitter_image = resolve_url(base, &content)
                    }
                    "og:site_name" if site_name.is_empty() => site_name = content,
                    _ => {}
                }
            }
        } else if tag_lower.starts_with("<link") {
            let rel_attr = attr_value(tag, "rel")
                .unwrap_or_default()
                .to_ascii_lowercase();
            if rel_attr.split_whitespace().any(|r| r == "icon") && icon.is_empty() {
                if let Some(href) = attr_value(tag, "href") {
                    icon = resolve_url(base, &href);
                }
            }
        }
        pos = start + end_rel + 1;
    }

    let title = if !og_title.is_empty() {
        og_title
    } else {
        extract_tag_text(head, head_lower, "<title", "</title>")
    };
    let description = if !og_desc.is_empty() {
        og_desc
    } else {
        meta_desc
    };
    let image = if !og_image.is_empty() {
        og_image
    } else {
        twitter_image
    };
    if site_name.is_empty() {
        site_name = base.host_str().unwrap_or_default().to_string();
    }
    if icon.is_empty() {
        icon = resolve_url(base, "/favicon.ico");
    }

    LinkPreview {
        url: base.to_string(),
        title,
        description,
        image,
        site_name,
        icon,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_open_graph_and_resolves_relative_urls() {
        let base = reqwest::Url::parse("https://example.com/posts/hello").unwrap();
        let html = r#"
          <html><head>
            <title>Fallback Title</title>
            <meta property="og:title" content="Box &amp; Net" />
            <meta name="description" content="Short summary" />
            <meta property="og:image" content="/img/card.png" />
            <link rel="shortcut icon" href="/icon.svg" />
          </head><body></body></html>
        "#;
        let p = parse_html(&base, html);
        assert_eq!(p.title, "Box & Net");
        assert_eq!(p.description, "Short summary");
        assert_eq!(p.image, "https://example.com/img/card.png");
        assert_eq!(p.icon, "https://example.com/icon.svg");
        assert_eq!(p.site_name, "example.com");
    }
}
