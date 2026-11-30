//! Sharing a note with people by email, and publishing notes at /public/@username/<id>.
use crate::{AppError, AppState, Res, auth::User, docs, email, sync, thumbnail};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

const MAX_SHARES: i64 = 100;

async fn owned(s: &AppState, user: &User, id: Uuid) -> Res<()> {
    if docs::owns(s, user.id, id).await? {
        Ok(())
    } else {
        Err(AppError::new(StatusCode::NOT_FOUND, "no such document"))
    }
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Share {
    email: String,
    role: String,
    /// Display name once they have an account; None while the invite is pending.
    name: Option<String>,
}

async fn shares(s: &AppState, id: Uuid) -> Res<Vec<Share>> {
    Ok(sqlx::query_as(
        "SELECT sh.email, sh.role, CASE WHEN u.id IS NULL THEN NULL ELSE COALESCE(NULLIF(u.display_name, ''), split_part(u.email, '@', 1)) END AS name
         FROM doc_shares sh LEFT JOIN users u ON u.email = sh.email WHERE sh.doc_id = $1 ORDER BY sh.created_at",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?)
}

/// Who a note is shared with, and whether it is public (owner only).
pub async fn list(State(s): State<AppState>, user: User, Path(id): Path<Uuid>) -> Res<Json<Value>> {
    owned(&s, &user, id).await?;
    let is_public: bool = sqlx::query_scalar("SELECT is_public FROM documents WHERE id = $1")
        .bind(id)
        .fetch_one(&s.db)
        .await?;
    Ok(Json(
        json!({ "shares": shares(&s, id).await?, "is_public": is_public }),
    ))
}

#[derive(Deserialize)]
pub struct Invite {
    email: String,
    role: String,
}

/// Shares a note with an email address (or changes their role). New invitees get an email with a link.
pub async fn invite(
    State(s): State<AppState>,
    user: User,
    Path(id): Path<Uuid>,
    Json(b): Json<Invite>,
) -> Res<Json<Value>> {
    owned(&s, &user, id).await?;
    let email = b.email.trim().to_lowercase();
    if !email::valid_address(&email) {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "enter a valid email",
        ));
    }
    if b.role != "view" && b.role != "edit" {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "role must be view or edit",
        ));
    }
    let (owner_email, owner_name, title): (String, String, String) = sqlx::query_as(
        "SELECT u.email, COALESCE(NULLIF(u.display_name, ''), split_part(u.email, '@', 1)), d.title FROM documents d JOIN users u ON u.id = d.user_id WHERE d.id = $1",
    )
    .bind(id)
    .fetch_one(&s.db)
    .await?;
    let title = sync::live_title(&s, id).await.unwrap_or(title);
    if email == owner_email {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "that's you; you already own this note",
        ));
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM doc_shares WHERE doc_id = $1")
        .bind(id)
        .fetch_one(&s.db)
        .await?;
    let inserted: bool = sqlx::query_scalar(
        "INSERT INTO doc_shares (doc_id, email, role) SELECT $1, $2, $3 WHERE $4 < $5 OR EXISTS (SELECT 1 FROM doc_shares WHERE doc_id = $1 AND email = $2)
         ON CONFLICT (doc_id, email) DO UPDATE SET role = EXCLUDED.role RETURNING (xmax = 0)",
    )
    .bind(id)
    .bind(&email)
    .bind(&b.role)
    .bind(count)
    .bind(MAX_SHARES)
    .fetch_optional(&s.db)
    .await?
    .ok_or_else(|| AppError::new(StatusCode::BAD_REQUEST, format!("a note can be shared with at most {MAX_SHARES} people")))?;

    // Only new invites send mail, and at most a few per recipient, so sharing can't be used to spam an address.
    if inserted && s.login_limiter.hit(&format!("invite:{email}")).is_none() {
        // One line each: titles come from the document and may hold anything.
        let one_line = |v: &str| v.split_whitespace().collect::<Vec<_>>().join(" ");
        let ctx = json!({
            "owner_name": one_line(&owner_name), "owner_email": owner_email, "title": one_line(&title), "role": b.role,
            "link": format!("{}/d/{id}", s.cfg.public_url), "preheader": format!("{} shared a note with you", one_line(&owner_name)),
        });
        if let Err(e) = s.email.send(email::kinds::SHARE_INVITE, &email, ctx).await {
            tracing::error!(error = %e, "invite mail failed"); // the share itself stands; the owner can send the link
        }
    }
    Ok(Json(json!({ "shares": shares(&s, id).await? })))
}

pub async fn revoke(
    State(s): State<AppState>,
    user: User,
    Path((id, email)): Path<(Uuid, String)>,
) -> Res<Json<Value>> {
    owned(&s, &user, id).await?;
    sqlx::query("DELETE FROM doc_shares WHERE doc_id = $1 AND email = $2")
        .bind(id)
        .bind(email.trim().to_lowercase())
        .execute(&s.db)
        .await?;
    Ok(Json(json!({ "shares": shares(&s, id).await? })))
}

#[derive(Deserialize)]
pub struct Publish {
    public: bool,
}

pub async fn set_public(
    State(s): State<AppState>,
    user: User,
    Path(id): Path<Uuid>,
    Json(b): Json<Publish>,
) -> Res<Json<Value>> {
    owned(&s, &user, id).await?;
    sqlx::query("UPDATE documents SET is_public = $2 WHERE id = $1")
        .bind(id)
        .bind(b.public)
        .execute(&s.db)
        .await?;
    if b.public {
        if let Ok((title, description, username)) = sqlx::query_as::<_, (String, String, String)>(
            "SELECT d.title, d.description, u.username FROM documents d JOIN users u ON u.id = d.user_id WHERE d.id = $1",
        )
        .bind(id)
        .fetch_one(&s.db)
        .await
        {
            let s2 = s.clone();
            tokio::spawn(async move {
                thumbnail::refresh(&s2, id, &title, &description, &username).await;
            });
        }
    } else {
        thumbnail::delete(&s, id).await;
    }
    Ok(Json(json!({ "is_public": b.public })))
}

#[derive(Serialize, sqlx::FromRow)]
struct PublicNote {
    id: Uuid,
    title: String,
    description: String,
    updated_at: DateTime<Utc>,
}

fn handle(h: &str) -> Res<String> {
    let u = h.strip_prefix('@').unwrap_or(h).to_lowercase();
    if crate::auth::valid_username(&u) {
        Ok(u)
    } else {
        Err(not_found())
    }
}
fn not_found() -> AppError {
    AppError::new(StatusCode::NOT_FOUND, "nothing public here")
}

async fn owner(s: &AppState, username: &str) -> Res<(Uuid, String, String)> {
    sqlx::query_as("SELECT id, COALESCE(NULLIF(display_name, ''), split_part(email, '@', 1)), username FROM users WHERE username = $1")
        .bind(username)
        .fetch_optional(&s.db)
        .await?
        .ok_or_else(not_found)
}

/// /public/@username: exists only while the user has at least one public note.
pub async fn profile(State(s): State<AppState>, Path(h): Path<String>) -> Res<Json<Value>> {
    let (id, name, username) = owner(&s, &handle(&h)?).await?;
    let notes: Vec<PublicNote> = sqlx::query_as("SELECT id, title, description, updated_at FROM documents WHERE user_id = $1 AND is_public ORDER BY updated_at DESC")
        .bind(id)
        .fetch_all(&s.db)
        .await?;
    if notes.is_empty() {
        return Err(not_found());
    }
    Ok(Json(
        json!({ "name": name, "username": username, "notes": notes }),
    ))
}

/// One public note, as a Yjs update the page renders read-only. Same 404 for private and missing notes.
pub async fn note(
    State(s): State<AppState>,
    Path((h, id)): Path<(String, Uuid)>,
) -> Res<Json<Value>> {
    let (owner_id, name, username) = owner(&s, &handle(&h)?).await?;
    let meta: Option<PublicNote> = sqlx::query_as("SELECT id, title, description, updated_at FROM documents WHERE id = $1 AND user_id = $2 AND is_public")
        .bind(id)
        .bind(owner_id)
        .fetch_optional(&s.db)
        .await?;
    let meta = meta.ok_or_else(not_found)?;
    let state = sync::snapshot(&s, id).await?;
    Ok(Json(
        json!({ "note": meta, "owner": { "name": name, "username": username }, "state": STANDARD.encode(state) }),
    ))
}

/// Social-card thumbnail (1200x630 SVG) for a public note, generated on demand and cached in ObjectStore (S3/fs).
pub async fn thumbnail(
    State(s): State<AppState>,
    Path((h, id)): Path<(String, Uuid)>,
) -> Res<impl IntoResponse> {
    let (owner_id, _name, username) = owner(&s, &handle(&h)?).await?;
    let meta: Option<PublicNote> = sqlx::query_as(
        "SELECT id, title, description, updated_at FROM documents WHERE id = $1 AND user_id = $2 AND is_public",
    )
    .bind(id)
    .bind(owner_id)
    .fetch_optional(&s.db)
    .await?;
    let meta = meta.ok_or_else(not_found)?;
    let bytes = thumbnail::get_or_generate(
        &s,
        id,
        &meta.title,
        &meta.description,
        &username,
        meta.updated_at,
    )
    .await?;
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, "image/svg+xml".parse().unwrap());
    headers.insert(header::CACHE_CONTROL, "public, max-age=60".parse().unwrap());
    Ok((headers, bytes))
}

/// Serves `/public/{handle}/{id}` with Open Graph & Twitter Card meta tags injected into `index.html` when WEB_DIR is set.
pub async fn public_page(
    State(s): State<AppState>,
    Path((h, id)): Path<(String, Uuid)>,
) -> Html<String> {
    let base_html = std::env::var("WEB_DIR")
        .ok()
        .and_then(|dir| std::fs::read_to_string(std::path::Path::new(&dir).join("index.html")).ok())
        .unwrap_or_else(|| {
            "<!doctype html><html lang=\"en\"><head><meta charset=\"UTF-8\" /><title>opennotes</title></head><body><div id=\"app\"></div></body></html>".to_string()
        });

    let Ok(uname) = handle(&h) else {
        return Html(base_html);
    };
    let Ok((owner_id, _name, username)) = owner(&s, &uname).await else {
        return Html(base_html);
    };
    let Ok(Some(meta)) = sqlx::query_as::<_, PublicNote>(
        "SELECT id, title, description, updated_at FROM documents WHERE id = $1 AND user_id = $2 AND is_public",
    )
    .bind(id)
    .bind(owner_id)
    .fetch_optional(&s.db)
    .await
    else {
        return Html(base_html);
    };

    let raw_title = if meta.title.trim().is_empty() {
        "Untitled"
    } else {
        meta.title.trim()
    };
    let page_title = thumbnail::xml_escape(&format!("{raw_title} · opennotes"));
    let og_title = thumbnail::xml_escape(raw_title);
    let desc_raw = if meta.description.trim().is_empty() {
        format!("A public note by @{username} on opennotes.")
    } else {
        meta.description.trim().to_string()
    };
    let og_desc = thumbnail::xml_escape(&desc_raw);
    let base_url = s.cfg.public_url.trim_end_matches('/');
    let url = thumbnail::xml_escape(&format!("{base_url}/public/@{username}/{id}"));
    let image = thumbnail::xml_escape(&format!("{base_url}/v1/public/@{username}/{id}/thumbnail"));

    let tags = format!(
        "<meta name=\"description\" content=\"{og_desc}\" />\
         <meta property=\"og:type\" content=\"article\" />\
         <meta property=\"og:title\" content=\"{og_title}\" />\
         <meta property=\"og:description\" content=\"{og_desc}\" />\
         <meta property=\"og:url\" content=\"{url}\" />\
         <meta property=\"og:image\" content=\"{image}\" />\
         <meta name=\"twitter:card\" content=\"summary_large_image\" />\
         <meta name=\"twitter:title\" content=\"{og_title}\" />\
         <meta name=\"twitter:description\" content=\"{og_desc}\" />\
         <meta name=\"twitter:image\" content=\"{image}\" />"
    );

    let html = base_html
        .replace("<title>opennotes</title>", &format!("<title>{page_title}</title>"))
        .replace("</head>", &format!("{tags}</head>"));
    Html(html)
}
