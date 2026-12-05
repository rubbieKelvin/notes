use crate::{AppError, AppState, Res, auth::User, docs, sync, text};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;
use yrs::{Map, ReadTxn, Transact, updates::decoder::Decode};

fn slugify(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        fallback.to_string()
    } else {
        out.chars().take(80).collect()
    }
}

async fn unique_space_slug(s: &AppState, user_id: Uuid, base: &str, exclude: Option<Uuid>) -> Res<String> {
    let base = slugify(base, "docs");
    let mut candidate = base.clone();
    for i in 1..100 {
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM spaces WHERE user_id = $1 AND slug = $2 AND ($3::UUID IS NULL OR id <> $3))",
        )
        .bind(user_id)
        .bind(&candidate)
        .bind(exclude)
        .fetch_one(&s.db)
        .await?;
        if !taken {
            return Ok(candidate);
        }
        candidate = format!("{base}-{}", i + 1);
    }
    Ok(format!("{base}-{}", &Uuid::new_v4().to_string()[..6]))
}

async fn unique_page_slug(s: &AppState, space_id: Uuid, base: &str, exclude: Option<Uuid>) -> Res<String> {
    let base = slugify(base, "page");
    let mut candidate = base.clone();
    for i in 1..100 {
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM space_pages WHERE space_id = $1 AND slug = $2 AND ($3::UUID IS NULL OR id <> $3))",
        )
        .bind(space_id)
        .bind(&candidate)
        .bind(exclude)
        .fetch_one(&s.db)
        .await?;
        if !taken {
            return Ok(candidate);
        }
        candidate = format!("{base}-{}", i + 1);
    }
    Ok(format!("{base}-{}", &Uuid::new_v4().to_string()[..6]))
}

fn new_doc_state(title: &str) -> Vec<u8> {
    let doc = yrs::Doc::new();
    let meta = doc.get_or_insert_map("meta");
    meta.insert(&mut doc.transact_mut(), "title", title);
    doc.transact()
        .encode_state_as_update_v1(&yrs::StateVector::default())
}

pub async fn access(s: &AppState, user_id: Uuid, space_id: Uuid) -> Res<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT CASE WHEN sp.user_id = $2 THEN 'owner' ELSE sh.role END
         FROM spaces sp
         LEFT JOIN space_shares sh ON sh.space_id = sp.id AND sh.email = (SELECT email FROM users WHERE id = $2)
         WHERE sp.id = $1",
    )
    .bind(space_id)
    .bind(user_id)
    .fetch_optional(&s.db)
    .await?
    .flatten())
}

async fn require_role(s: &AppState, user: &User, space_id: Uuid, write: bool) -> Res<String> {
    let role = access(s, user.id, space_id)
        .await?
        .ok_or_else(|| AppError::new(StatusCode::NOT_FOUND, "no such documentation space"))?;
    if write && role != "owner" && role != "edit" {
        return Err(AppError::new(StatusCode::FORBIDDEN, "read-only access"));
    }
    Ok(role)
}

async fn require_owner(s: &AppState, user: &User, space_id: Uuid) -> Res<()> {
    let role = require_role(s, user, space_id, true).await?;
    if role != "owner" {
        return Err(AppError::new(StatusCode::FORBIDDEN, "owner access required"));
    }
    Ok(())
}

#[derive(Serialize, sqlx::FromRow)]
pub struct SpaceSummary {
    id: Uuid,
    title: String,
    slug: String,
    description: String,
    icon: String,
    accent_color: String,
    is_public: bool,
    default_version_id: Option<Uuid>,
    published_version_label: Option<String>,
    page_count: i64,
    role: String,
    owner_name: String,
    owner_username: Option<String>,
    updated_at: DateTime<Utc>,
}

pub async fn list(State(s): State<AppState>, user: User) -> Res<Json<Vec<SpaceSummary>>> {
    let rows = sqlx::query_as(
        "SELECT sp.id, sp.title, sp.slug, sp.description, sp.icon, sp.accent_color,
                sp.is_public, sp.default_version_id,
                v.label AS published_version_label,
                (SELECT COUNT(*) FROM space_pages p WHERE p.space_id = sp.id AND p.kind = 'page') AS page_count,
                CASE WHEN sp.user_id = $1 THEN 'owner' ELSE sh.role END AS role,
                COALESCE(NULLIF(o.display_name, ''), split_part(o.email, '@', 1)) AS owner_name,
                o.username AS owner_username,
                sp.updated_at
         FROM spaces sp
         JOIN users o ON o.id = sp.user_id
         LEFT JOIN space_shares sh ON sh.space_id = sp.id AND sh.email = (SELECT email FROM users WHERE id = $1)
         LEFT JOIN space_versions v ON v.id = sp.default_version_id
         WHERE sp.user_id = $1 OR sh.email IS NOT NULL
         ORDER BY sp.updated_at DESC",
    )
    .bind(user.id)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
pub struct CreateSpace {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon: String,
    #[serde(default)]
    accent_color: String,
}

pub async fn create(
    State(s): State<AppState>,
    user: User,
    body: Option<Json<CreateSpace>>,
) -> Res<(StatusCode, Json<Value>)> {
    let req = body.map(|b| b.0).unwrap_or(CreateSpace {
        title: String::new(),
        description: String::new(),
        icon: String::new(),
        accent_color: String::new(),
    });
    let title: String = {
        let t = req.title.trim();
        if t.is_empty() {
            "Untitled Docs".to_string()
        } else {
            t.chars().take(120).collect()
        }
    };
    let slug = unique_space_slug(&s, user.id, &title, None).await?;
    let desc: String = req.description.trim().chars().take(300).collect();
    let icon: String = req.icon.trim().chars().take(32).collect();
    let accent: String = req.accent_color.trim().chars().take(32).collect();

    let mut tx = s.db.begin().await?;
    let space_id: Uuid = sqlx::query_scalar(
        "INSERT INTO spaces (user_id, title, slug, description, icon, accent_color)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(user.id)
    .bind(&title)
    .bind(&slug)
    .bind(&desc)
    .bind(&icon)
    .bind(&accent)
    .fetch_one(&mut *tx)
    .await?;

    // Seed an initial Welcome page so every new space opens ready to write.
    let doc_id: Uuid = sqlx::query_scalar(
        "INSERT INTO documents (user_id, space_id, title, yjs_state) VALUES ($1, $2, 'Welcome', $3) RETURNING id",
    )
    .bind(user.id)
    .bind(space_id)
    .bind(new_doc_state("Welcome"))
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO space_pages (space_id, kind, title, slug, doc_id, position)
         VALUES ($1, 'page', 'Welcome', 'welcome', $2, 0)",
    )
    .bind(space_id)
    .bind(doc_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": space_id, "title": title, "slug": slug })),
    ))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct DraftPage {
    id: Uuid,
    parent_id: Option<Uuid>,
    kind: String,
    title: String,
    slug: String,
    doc_id: Option<Uuid>,
    position: i32,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct SpaceVersion {
    id: Uuid,
    label: String,
    published_at: DateTime<Utc>,
}

pub async fn get(State(s): State<AppState>, user: User, Path(id): Path<Uuid>) -> Res<Json<Value>> {
    let role = require_role(&s, &user, id, false).await?;
    let space: SpaceSummary = sqlx::query_as(
        "SELECT sp.id, sp.title, sp.slug, sp.description, sp.icon, sp.accent_color,
                sp.is_public, sp.default_version_id,
                v.label AS published_version_label,
                (SELECT COUNT(*) FROM space_pages p WHERE p.space_id = sp.id AND p.kind = 'page') AS page_count,
                $2 AS role,
                COALESCE(NULLIF(o.display_name, ''), split_part(o.email, '@', 1)) AS owner_name,
                o.username AS owner_username,
                sp.updated_at
         FROM spaces sp
         JOIN users o ON o.id = sp.user_id
         LEFT JOIN space_versions v ON v.id = sp.default_version_id
         WHERE sp.id = $1",
    )
    .bind(id)
    .bind(&role)
    .fetch_one(&s.db)
    .await?;

    let pages: Vec<DraftPage> = sqlx::query_as(
        "SELECT id, parent_id, kind, title, slug, doc_id, position
         FROM space_pages WHERE space_id = $1 ORDER BY position ASC, created_at ASC",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;

    let versions: Vec<SpaceVersion> = sqlx::query_as(
        "SELECT id, label, published_at FROM space_versions WHERE space_id = $1 ORDER BY published_at DESC",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;

    Ok(Json(json!({ "space": space, "pages": pages, "versions": versions })))
}

#[derive(Deserialize)]
pub struct UpdateSpace {
    title: Option<String>,
    slug: Option<String>,
    description: Option<String>,
    icon: Option<String>,
    accent_color: Option<String>,
    is_public: Option<bool>,
    default_version_id: Option<Uuid>,
}

pub async fn update(
    State(s): State<AppState>,
    user: User,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateSpace>,
) -> Res<Json<Value>> {
    require_role(&s, &user, id, true).await?;
    let owner_id: Uuid = sqlx::query_scalar("SELECT user_id FROM spaces WHERE id = $1")
        .bind(id)
        .fetch_one(&s.db)
        .await?;

    if let Some(title) = body.title {
        let t: String = title.trim().chars().take(120).collect();
        if !t.is_empty() {
            sqlx::query("UPDATE spaces SET title = $2, updated_at = NOW() WHERE id = $1")
                .bind(id)
                .bind(&t)
                .execute(&s.db)
                .await?;
        }
    }
    if let Some(raw_slug) = body.slug {
        let slug = unique_space_slug(&s, owner_id, &raw_slug, Some(id)).await?;
        sqlx::query("UPDATE spaces SET slug = $2, updated_at = NOW() WHERE id = $1")
            .bind(id)
            .bind(&slug)
            .execute(&s.db)
            .await?;
    }
    if let Some(desc) = body.description {
        let d: String = desc.trim().chars().take(300).collect();
        sqlx::query("UPDATE spaces SET description = $2, updated_at = NOW() WHERE id = $1")
            .bind(id)
            .bind(&d)
            .execute(&s.db)
            .await?;
    }
    if let Some(icon) = body.icon {
        let ic: String = icon.trim().chars().take(32).collect();
        sqlx::query("UPDATE spaces SET icon = $2, updated_at = NOW() WHERE id = $1")
            .bind(id)
            .bind(&ic)
            .execute(&s.db)
            .await?;
    }
    if let Some(accent) = body.accent_color {
        let ac: String = accent.trim().chars().take(32).collect();
        sqlx::query("UPDATE spaces SET accent_color = $2, updated_at = NOW() WHERE id = $1")
            .bind(id)
            .bind(&ac)
            .execute(&s.db)
            .await?;
    }
    if let Some(pub_flag) = body.is_public {
        sqlx::query("UPDATE spaces SET is_public = $2, updated_at = NOW() WHERE id = $1")
            .bind(id)
            .bind(pub_flag)
            .execute(&s.db)
            .await?;
    }
    if let Some(ver_id) = body.default_version_id {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM space_versions WHERE id = $1 AND space_id = $2)",
        )
        .bind(ver_id)
        .bind(id)
        .fetch_one(&s.db)
        .await?;
        if exists {
            sqlx::query("UPDATE spaces SET default_version_id = $2, updated_at = NOW() WHERE id = $1")
                .bind(id)
                .bind(ver_id)
                .execute(&s.db)
                .await?;
        }
    }

    let updated_slug: String = sqlx::query_scalar("SELECT slug FROM spaces WHERE id = $1")
        .bind(id)
        .fetch_one(&s.db)
        .await?;
    Ok(Json(json!({ "ok": true, "slug": updated_slug })))
}

pub async fn remove(State(s): State<AppState>, user: User, Path(id): Path<Uuid>) -> Res<StatusCode> {
    require_owner(&s, &user, id).await?;
    sqlx::query("DELETE FROM spaces WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, sqlx::FromRow)]
pub struct SpaceShare {
    email: String,
    role: String,
    name: Option<String>,
}

pub async fn list_shares(State(s): State<AppState>, user: User, Path(id): Path<Uuid>) -> Res<Json<Value>> {
    require_owner(&s, &user, id).await?;
    let is_public: bool = sqlx::query_scalar("SELECT is_public FROM spaces WHERE id = $1")
        .bind(id)
        .fetch_one(&s.db)
        .await?;
    let shares: Vec<SpaceShare> = sqlx::query_as(
        "SELECT sh.email, sh.role,
                CASE WHEN u.id IS NULL THEN NULL ELSE COALESCE(NULLIF(u.display_name, ''), split_part(u.email, '@', 1)) END AS name
         FROM space_shares sh LEFT JOIN users u ON u.email = sh.email
         WHERE sh.space_id = $1 ORDER BY sh.created_at",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(json!({ "shares": shares, "is_public": is_public })))
}

#[derive(Deserialize)]
pub struct InviteShare {
    email: String,
    role: String,
}

pub async fn invite_share(
    State(s): State<AppState>,
    user: User,
    Path(id): Path<Uuid>,
    Json(body): Json<InviteShare>,
) -> Res<StatusCode> {
    require_owner(&s, &user, id).await?;
    let email = body.email.trim().to_lowercase();
    if !email.contains('@') || email.len() > 254 {
        return Err(AppError::new(StatusCode::BAD_REQUEST, "invalid email"));
    }
    if body.role != "view" && body.role != "edit" {
        return Err(AppError::new(StatusCode::BAD_REQUEST, "role must be view or edit"));
    }
    let owner_email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_one(&s.db)
        .await?;
    if email == owner_email.to_lowercase() {
        return Err(AppError::new(StatusCode::BAD_REQUEST, "you already own this space"));
    }
    sqlx::query(
        "INSERT INTO space_shares (space_id, email, role) VALUES ($1, $2, $3)
         ON CONFLICT (space_id, email) DO UPDATE SET role = EXCLUDED.role",
    )
    .bind(id)
    .bind(&email)
    .bind(&body.role)
    .execute(&s.db)
    .await?;
    Ok(StatusCode::CREATED)
}

pub async fn revoke_share(
    State(s): State<AppState>,
    user: User,
    Path((id, email)): Path<(Uuid, String)>,
) -> Res<StatusCode> {
    require_owner(&s, &user, id).await?;
    sqlx::query("DELETE FROM space_shares WHERE space_id = $1 AND email = $2")
        .bind(id)
        .bind(email.trim().to_lowercase())
        .execute(&s.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct CreatePage {
    kind: String,
    #[serde(default)]
    title: String,
    parent_id: Option<Uuid>,
    source_doc_id: Option<Uuid>,
}

pub async fn create_page(
    State(s): State<AppState>,
    user: User,
    Path(space_id): Path<Uuid>,
    Json(body): Json<CreatePage>,
) -> Res<(StatusCode, Json<DraftPage>)> {
    require_role(&s, &user, space_id, true).await?;
    if body.kind != "section" && body.kind != "page" {
        return Err(AppError::new(StatusCode::BAD_REQUEST, "kind must be section or page"));
    }
    if let Some(pid) = body.parent_id {
        let valid: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM space_pages WHERE id = $1 AND space_id = $2)",
        )
        .bind(pid)
        .bind(space_id)
        .fetch_one(&s.db)
        .await?;
        if !valid {
            return Err(AppError::new(StatusCode::BAD_REQUEST, "invalid parent_id"));
        }
    }

    let owner_id: Uuid = sqlx::query_scalar("SELECT user_id FROM spaces WHERE id = $1")
        .bind(space_id)
        .fetch_one(&s.db)
        .await?;

    let mut title: String = body.title.trim().chars().take(120).collect();
    if title.is_empty() {
        title = if body.kind == "section" {
            "New Section".to_string()
        } else {
            "Untitled Page".to_string()
        };
    }

    let mut doc_id: Option<Uuid> = None;
    if body.kind == "page" {
        let initial_state = if let Some(src_id) = body.source_doc_id {
            if docs::access(&s, user.id, src_id).await?.is_none() {
                return Err(AppError::new(StatusCode::NOT_FOUND, "source note not found"));
            }
            let snap = sync::snapshot(&s, src_id).await?;
            if body.title.trim().is_empty() {
                let src_title: String = sqlx::query_scalar("SELECT title FROM documents WHERE id = $1")
                    .bind(src_id)
                    .fetch_one(&s.db)
                    .await?;
                if !src_title.trim().is_empty() {
                    title = src_title;
                }
            }
            snap
        } else {
            new_doc_state(&title)
        };
        let created_doc: Uuid = sqlx::query_scalar(
            "INSERT INTO documents (user_id, space_id, title, yjs_state) VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(owner_id)
        .bind(space_id)
        .bind(&title)
        .bind(&initial_state)
        .fetch_one(&s.db)
        .await?;
        doc_id = Some(created_doc);
    }

    let slug = unique_page_slug(&s, space_id, &title, None).await?;
    let next_pos: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM space_pages WHERE space_id = $1 AND parent_id IS NOT DISTINCT FROM $2",
    )
    .bind(space_id)
    .bind(body.parent_id)
    .fetch_one(&s.db)
    .await?;

    let page: DraftPage = sqlx::query_as(
        "INSERT INTO space_pages (space_id, parent_id, kind, title, slug, doc_id, position)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING id, parent_id, kind, title, slug, doc_id, position",
    )
    .bind(space_id)
    .bind(body.parent_id)
    .bind(&body.kind)
    .bind(&title)
    .bind(&slug)
    .bind(doc_id)
    .bind(next_pos)
    .fetch_one(&s.db)
    .await?;

    sqlx::query("UPDATE spaces SET updated_at = NOW() WHERE id = $1")
        .bind(space_id)
        .execute(&s.db)
        .await?;

    Ok((StatusCode::CREATED, Json(page)))
}

#[derive(Deserialize)]
pub struct UpdatePage {
    title: Option<String>,
    slug: Option<String>,
    parent_id: Option<Option<Uuid>>,
    position: Option<i32>,
}

pub async fn update_page(
    State(s): State<AppState>,
    user: User,
    Path((space_id, page_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdatePage>,
) -> Res<Json<DraftPage>> {
    require_role(&s, &user, space_id, true).await?;
    let existing: Option<DraftPage> = sqlx::query_as(
        "SELECT id, parent_id, kind, title, slug, doc_id, position FROM space_pages WHERE id = $1 AND space_id = $2",
    )
    .bind(page_id)
    .bind(space_id)
    .fetch_optional(&s.db)
    .await?;
    let existing = existing.ok_or_else(|| AppError::new(StatusCode::NOT_FOUND, "page not found"))?;

    if let Some(title) = body.title {
        let t: String = title.trim().chars().take(120).collect();
        if !t.is_empty() {
            sqlx::query("UPDATE space_pages SET title = $2, updated_at = NOW() WHERE id = $1")
                .bind(page_id)
                .bind(&t)
                .execute(&s.db)
                .await?;
            if let Some(doc_id) = existing.doc_id {
                sqlx::query("UPDATE documents SET title = $2 WHERE id = $1")
                    .bind(doc_id)
                    .bind(&t)
                    .execute(&s.db)
                    .await?;
            }
        }
    }
    if let Some(raw_slug) = body.slug {
        let slug = unique_page_slug(&s, space_id, &raw_slug, Some(page_id)).await?;
        sqlx::query("UPDATE space_pages SET slug = $2, updated_at = NOW() WHERE id = $1")
            .bind(page_id)
            .bind(&slug)
            .execute(&s.db)
            .await?;
    }
    if let Some(parent_opt) = body.parent_id {
        if parent_opt == Some(page_id) {
            return Err(AppError::new(StatusCode::BAD_REQUEST, "cannot parent page to itself"));
        }
        sqlx::query("UPDATE space_pages SET parent_id = $2, updated_at = NOW() WHERE id = $1")
            .bind(page_id)
            .bind(parent_opt)
            .execute(&s.db)
            .await?;
    }
    if let Some(pos) = body.position {
        sqlx::query("UPDATE space_pages SET position = $2, updated_at = NOW() WHERE id = $1")
            .bind(page_id)
            .bind(pos)
            .execute(&s.db)
            .await?;
    }

    let updated: DraftPage = sqlx::query_as(
        "SELECT id, parent_id, kind, title, slug, doc_id, position FROM space_pages WHERE id = $1",
    )
    .bind(page_id)
    .fetch_one(&s.db)
    .await?;
    Ok(Json(updated))
}

#[derive(Deserialize)]
pub struct ReorderItem {
    id: Uuid,
    parent_id: Option<Uuid>,
    position: i32,
}

#[derive(Deserialize)]
pub struct ReorderPages {
    items: Vec<ReorderItem>,
}

pub async fn reorder_pages(
    State(s): State<AppState>,
    user: User,
    Path(space_id): Path<Uuid>,
    Json(body): Json<ReorderPages>,
) -> Res<StatusCode> {
    require_role(&s, &user, space_id, true).await?;
    let mut tx = s.db.begin().await?;
    for item in body.items {
        if item.parent_id == Some(item.id) {
            continue;
        }
        sqlx::query(
            "UPDATE space_pages SET parent_id = $3, position = $4, updated_at = NOW()
             WHERE id = $1 AND space_id = $2",
        )
        .bind(item.id)
        .bind(space_id)
        .bind(item.parent_id)
        .bind(item.position)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_page(
    State(s): State<AppState>,
    user: User,
    Path((space_id, page_id)): Path<(Uuid, Uuid)>,
) -> Res<StatusCode> {
    require_role(&s, &user, space_id, true).await?;
    let doc_id: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT doc_id FROM space_pages WHERE id = $1 AND space_id = $2",
    )
    .bind(page_id)
    .bind(space_id)
    .fetch_optional(&s.db)
    .await?;
    let Some(doc_id) = doc_id else {
        return Err(AppError::new(StatusCode::NOT_FOUND, "page not found"));
    };
    sqlx::query("DELETE FROM space_pages WHERE id = $1 AND space_id = $2")
        .bind(page_id)
        .bind(space_id)
        .execute(&s.db)
        .await?;
    if let Some(did) = doc_id {
        sqlx::query("DELETE FROM documents WHERE id = $1 AND space_id = $2")
            .bind(did)
            .bind(space_id)
            .execute(&s.db)
            .await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct PublishReq {
    mode: String, // "update" | "new"
    version_id: Option<Uuid>,
    label: Option<String>,
}

pub async fn publish(
    State(s): State<AppState>,
    user: User,
    Path(space_id): Path<Uuid>,
    Json(body): Json<PublishReq>,
) -> Res<Json<SpaceVersion>> {
    require_role(&s, &user, space_id, true).await?;
    let pages: Vec<DraftPage> = sqlx::query_as(
        "SELECT id, parent_id, kind, title, slug, doc_id, position
         FROM space_pages WHERE space_id = $1 ORDER BY position ASC, created_at ASC",
    )
    .bind(space_id)
    .fetch_all(&s.db)
    .await?;

    // Snapshot Yjs state & plain text for every page before opening the DB transaction.
    let mut snapshots: Vec<(DraftPage, Option<Vec<u8>>, String)> = Vec::with_capacity(pages.len());
    for p in pages {
        if let Some(did) = p.doc_id {
            let state = sync::snapshot(&s, did).await?;
            let doc = yrs::Doc::new();
            if let Ok(update) = yrs::Update::decode_v1(&state) {
                let _ = doc.transact_mut().apply_update(update);
            }
            let (doc_title, plain) = text::serialize(&doc);
            let effective_title = if p.title.trim().is_empty() && !doc_title.trim().is_empty() {
                doc_title
            } else {
                p.title.clone()
            };
            let mut p2 = p;
            p2.title = effective_title;
            snapshots.push((p2, Some(state), plain));
        } else {
            snapshots.push((p, None, String::new()));
        }
    }

    let mut tx = s.db.begin().await?;
    let target_version_id: Uuid = if body.mode == "update" {
        let vid = match body.version_id {
            Some(v) => Some(v),
            None => sqlx::query_scalar("SELECT default_version_id FROM spaces WHERE id = $1")
                .bind(space_id)
                .fetch_one(&mut *tx)
                .await?,
        };
        if let Some(v) = vid {
            sqlx::query(
                "UPDATE space_versions SET published_at = NOW(), published_by = $2 WHERE id = $1 AND space_id = $3",
            )
            .bind(v)
            .bind(user.id)
            .bind(space_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query("DELETE FROM space_published_pages WHERE version_id = $1")
                .bind(v)
                .execute(&mut *tx)
                .await?;
            v
        } else {
            // No existing version to update: create v1.0
            let v: Uuid = sqlx::query_scalar(
                "INSERT INTO space_versions (space_id, label, published_by) VALUES ($1, 'v1.0', $2) RETURNING id",
            )
            .bind(space_id)
            .bind(user.id)
            .fetch_one(&mut *tx)
            .await?;
            sqlx::query("UPDATE spaces SET default_version_id = $2 WHERE id = $1")
                .bind(space_id)
                .bind(v)
                .execute(&mut *tx)
                .await?;
            v
        }
    } else {
        let existing_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM space_versions WHERE space_id = $1")
            .bind(space_id)
            .fetch_one(&mut *tx)
            .await?;
        let base_label: String = body
            .label
            .unwrap_or_default()
            .trim()
            .chars()
            .take(40)
            .collect();
        let mut label = if base_label.is_empty() {
            format!("v{}.0", existing_count + 1)
        } else {
            base_label.clone()
        };
        for i in 1..50 {
            let taken: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM space_versions WHERE space_id = $1 AND label = $2)",
            )
            .bind(space_id)
            .bind(&label)
            .fetch_one(&mut *tx)
            .await?;
            if !taken {
                break;
            }
            label = format!("{}-{}", if base_label.is_empty() { format!("v{}", existing_count + 1) } else { base_label.clone() }, i + 1);
        }
        let v: Uuid = sqlx::query_scalar(
            "INSERT INTO space_versions (space_id, label, published_by) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(space_id)
        .bind(&label)
        .bind(user.id)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query("UPDATE spaces SET default_version_id = $2, updated_at = NOW() WHERE id = $1")
            .bind(space_id)
            .bind(v)
            .execute(&mut *tx)
            .await?;
        v
    };

    for (p, state, plain) in snapshots {
        sqlx::query(
            "INSERT INTO space_published_pages (version_id, page_id, parent_page_id, kind, title, slug, position, yjs_state, plain_text)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(target_version_id)
        .bind(p.id)
        .bind(p.parent_id)
        .bind(&p.kind)
        .bind(&p.title)
        .bind(&p.slug)
        .bind(p.position)
        .bind(state)
        .bind(&plain)
        .execute(&mut *tx)
        .await?;
    }

    let ver: SpaceVersion = sqlx::query_as(
        "SELECT id, label, published_at FROM space_versions WHERE id = $1",
    )
    .bind(target_version_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(ver))
}

pub async fn delete_version(
    State(s): State<AppState>,
    user: User,
    Path((space_id, version_id)): Path<(Uuid, Uuid)>,
) -> Res<StatusCode> {
    require_role(&s, &user, space_id, true).await?;
    sqlx::query("DELETE FROM space_versions WHERE id = $1 AND space_id = $2")
        .bind(version_id)
        .bind(space_id)
        .execute(&s.db)
        .await?;
    // If default_version_id pointed to the deleted version, fall back to the newest remaining one.
    sqlx::query(
        "UPDATE spaces SET default_version_id = (
            SELECT id FROM space_versions WHERE space_id = $1 ORDER BY published_at DESC LIMIT 1
         ) WHERE id = $1 AND default_version_id = $2",
    )
    .bind(space_id)
    .bind(version_id)
    .execute(&s.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct ReadQuery {
    v: Option<String>,
    page: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct PublishedTreeItem {
    page_id: Uuid,
    parent_page_id: Option<Uuid>,
    kind: String,
    title: String,
    slug: String,
    position: i32,
}

#[derive(sqlx::FromRow)]
struct SpaceAuthRow {
    id: Uuid,
    title: String,
    slug: String,
    description: String,
    icon: String,
    accent_color: String,
    is_public: bool,
    default_version_id: Option<Uuid>,
    owner_name: String,
    owner_username: String,
}

async fn resolve_reader_space(
    s: &AppState,
    user: Option<&User>,
    raw_handle: &str,
    site_slug: &str,
    version_label: Option<&str>,
) -> Res<(SpaceAuthRow, SpaceVersion, Vec<SpaceVersion>)> {
    let handle = raw_handle.trim().trim_start_matches('@').to_lowercase();
    let space: Option<SpaceAuthRow> = sqlx::query_as(
        "SELECT sp.id, sp.title, sp.slug, sp.description, sp.icon, sp.accent_color,
                sp.is_public, sp.default_version_id,
                COALESCE(NULLIF(u.display_name, ''), split_part(u.email, '@', 1)) AS owner_name,
                u.username AS owner_username
         FROM spaces sp
         JOIN users u ON u.id = sp.user_id
         WHERE u.username = $1 AND sp.slug = $2",
    )
    .bind(&handle)
    .bind(site_slug.trim())
    .fetch_optional(&s.db)
    .await?;

    let space = space.ok_or_else(|| AppError::new(StatusCode::NOT_FOUND, "documentation not found"))?;
    if !space.is_public {
        let Some(u) = user else {
            return Err(AppError::new(StatusCode::UNAUTHORIZED, "sign in required"));
        };
        if access(s, u.id, space.id).await?.is_none() {
            return Err(AppError::new(StatusCode::NOT_FOUND, "documentation not found"));
        }
    }

    let versions: Vec<SpaceVersion> = sqlx::query_as(
        "SELECT id, label, published_at FROM space_versions WHERE space_id = $1 ORDER BY published_at DESC",
    )
    .bind(space.id)
    .fetch_all(&s.db)
    .await?;

    if versions.is_empty() {
        return Err(AppError::new(StatusCode::NOT_FOUND, "not published yet"));
    }

    let active_version = if let Some(lbl) = version_label.filter(|l| !l.trim().is_empty()) {
        versions
            .iter()
            .find(|v| v.label == lbl.trim())
            .ok_or_else(|| AppError::new(StatusCode::NOT_FOUND, "version not found"))?
    } else if let Some(def_id) = space.default_version_id {
        versions.iter().find(|v| v.id == def_id).unwrap_or(&versions[0])
    } else {
        &versions[0]
    };

    let active = SpaceVersion {
        id: active_version.id,
        label: active_version.label.clone(),
        published_at: active_version.published_at,
    };
    Ok((space, active, versions))
}

pub async fn read(
    State(s): State<AppState>,
    user: Option<User>,
    Path((handle, site_slug)): Path<(String, String)>,
    Query(q): Query<ReadQuery>,
) -> Res<Json<Value>> {
    let (space, version, versions) =
        resolve_reader_space(&s, user.as_ref(), &handle, &site_slug, q.v.as_deref()).await?;

    let tree: Vec<PublishedTreeItem> = sqlx::query_as(
        "SELECT page_id, parent_page_id, kind, title, slug, position
         FROM space_published_pages WHERE version_id = $1 ORDER BY position ASC",
    )
    .bind(version.id)
    .fetch_all(&s.db)
    .await?;

    let target_slug = q.page.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let page_row: Option<(Uuid, String, String, Option<Vec<u8>>)> = if let Some(ps) = target_slug {
        sqlx::query_as(
            "SELECT page_id, title, slug, yjs_state FROM space_published_pages
             WHERE version_id = $1 AND slug = $2 AND kind = 'page'",
        )
        .bind(version.id)
        .bind(ps)
        .fetch_optional(&s.db)
        .await?
    } else {
        sqlx::query_as(
            "SELECT page_id, title, slug, yjs_state FROM space_published_pages
             WHERE version_id = $1 AND kind = 'page' ORDER BY position ASC LIMIT 1",
        )
        .bind(version.id)
        .fetch_optional(&s.db)
        .await?
    };

    let page_json = page_row.map(|(page_id, title, slug, state)| {
        json!({
            "page_id": page_id,
            "title": title,
            "slug": slug,
            "state": STANDARD.encode(state.unwrap_or_default()),
        })
    });

    Ok(Json(json!({
        "space": {
            "id": space.id,
            "title": space.title,
            "slug": space.slug,
            "description": space.description,
            "icon": space.icon,
            "accent_color": space.accent_color,
            "is_public": space.is_public,
            "owner_name": space.owner_name,
            "owner_username": space.owner_username,
        },
        "version": version,
        "versions": versions,
        "tree": tree,
        "page": page_json,
    })))
}

#[derive(Deserialize)]
pub struct SearchQuery {
    q: String,
    v: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct SearchHit {
    page_id: Uuid,
    title: String,
    slug: String,
    section_title: Option<String>,
    snippet: String,
}

pub async fn search(
    State(s): State<AppState>,
    user: Option<User>,
    Path((handle, site_slug)): Path<(String, String)>,
    Query(q): Query<SearchQuery>,
) -> Res<Json<Vec<SearchHit>>> {
    let (space, version, _) =
        resolve_reader_space(&s, user.as_ref(), &handle, &site_slug, q.v.as_deref()).await?;
    let term = q.q.trim();
    if term.is_empty() {
        return Ok(Json(vec![]));
    }
    let _ = space;

    let like_pat = format!("%{}%", term.replace('%', "\\%").replace('_', "\\_"));
    let hits: Vec<SearchHit> = sqlx::query_as(
        "WITH q AS (SELECT websearch_to_tsquery('english', $2) AS tsq)
         SELECT p.page_id, p.title, p.slug,
                sec.title AS section_title,
                COALESCE(
                    NULLIF(ts_headline('english', p.plain_text, q.tsq, 'StartSel=<mark>, StopSel=</mark>, MaxFragments=1, MaxWords=22, MinWords=6'), ''),
                    LEFT(p.plain_text, 140)
                ) AS snippet
         FROM space_published_pages p
         CROSS JOIN q
         LEFT JOIN space_published_pages sec ON sec.version_id = p.version_id AND sec.page_id = p.parent_page_id AND sec.kind = 'section'
         WHERE p.version_id = $1 AND p.kind = 'page'
           AND ((q.tsq <> ''::tsquery AND p.search_vec @@ q.tsq) OR p.title ILIKE $3 OR p.plain_text ILIKE $3)
         ORDER BY
           CASE WHEN p.title ILIKE $3 THEN 0 ELSE 1 END,
           ts_rank(p.search_vec, q.tsq) DESC,
           p.position ASC
         LIMIT 20",
    )
    .bind(version.id)
    .bind(term)
    .bind(&like_pat)
    .fetch_all(&s.db)
    .await?;

    Ok(Json(hits))
}
