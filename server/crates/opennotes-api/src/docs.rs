use crate::{AppError, AppState, Res, auth::User, crypto, pdf, pdf_img, sync, text};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{StatusCode, header::{CONTENT_DISPOSITION, CONTENT_TYPE}},
    response::IntoResponse,
};
use chrono::{DateTime, Utc};
use object_store::{ObjectStoreExt, path::Path as StorePath};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashMap, time::Duration};
use uuid::Uuid;
use yrs::{Map, ReadTxn, Transact};

#[derive(Serialize, sqlx::FromRow)]
pub struct DocInfo {
    id: Uuid,
    title: String,
    description: String,
    mcp_exposed_slug: Option<String>,
    is_public: bool,
    updated_at: DateTime<Utc>,
    /// owner, edit or view
    role: String,
    owner_name: String,
    owner_username: Option<String>,
    /// This user's own tags for the note.
    tags: Vec<String>,
}

/// The user's own notes and the ones shared with them, newest first.
pub async fn list(State(s): State<AppState>, user: User) -> Res<Json<Vec<DocInfo>>> {
    let rows = sqlx::query_as(
        "SELECT d.id, d.title, d.description, d.is_public, d.updated_at,
                CASE WHEN d.user_id = $1 THEN d.mcp_exposed_slug END AS mcp_exposed_slug,
                CASE WHEN d.user_id = $1 THEN 'owner' ELSE sh.role END AS role,
                COALESCE(NULLIF(o.display_name, ''), split_part(o.email, '@', 1)) AS owner_name, o.username AS owner_username,
                COALESCE((SELECT array_agg(t.tag ORDER BY lower(t.tag)) FROM note_tags t WHERE t.doc_id = d.id AND t.user_id = $1), '{}') AS tags
         FROM documents d
         JOIN users o ON o.id = d.user_id
         LEFT JOIN doc_shares sh ON sh.doc_id = d.id AND sh.email = (SELECT email FROM users WHERE id = $1)
         WHERE d.user_id = $1 OR sh.email IS NOT NULL
         ORDER BY d.updated_at DESC",
    )
    .bind(user.id)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

/// The note's tabs as [{id, title}], for linking to one tab ([[ picker). Empty for a note without tabs.
pub async fn tabs(State(s): State<AppState>, user: User, Path(id): Path<Uuid>) -> Res<Json<Value>> {
    if access(&s, user.id, id).await?.is_none() {
        return Err(AppError::new(StatusCode::NOT_FOUND, "no such document"));
    }
    let doc = yrs::Doc::new();
    let update =
        <yrs::Update as yrs::updates::decoder::Decode>::decode_v1(&sync::snapshot(&s, id).await?)
            .map_err(|_| AppError::new(StatusCode::INTERNAL_SERVER_ERROR, "corrupt document"))?;
    doc.transact_mut()
        .apply_update(update)
        .map_err(|_| AppError::new(StatusCode::INTERNAL_SERVER_ERROR, "corrupt document"))?;
    Ok(Json(json!(
        text::tab_list(&doc)
            .into_iter()
            .map(|(id, title)| json!({ "id": id, "title": title }))
            .collect::<Vec<_>>()
    )))
}

/// "owner", "edit" or "view" for a note the user may open; None otherwise.
pub async fn access(s: &AppState, user: Uuid, doc: Uuid) -> Res<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT CASE WHEN d.user_id = $2 THEN 'owner' ELSE sh.role END
         FROM documents d LEFT JOIN doc_shares sh ON sh.doc_id = d.id AND sh.email = (SELECT email FROM users WHERE id = $2)
         WHERE d.id = $1",
    )
    .bind(doc)
    .bind(user)
    .fetch_optional(&s.db)
    .await?
    .flatten())
}

#[derive(Deserialize, Default)]
pub struct CreateDoc {
    #[serde(default)]
    title: String,
}

/// A new page, optionally already titled (the switcher's "Create “…”"). The title goes into the
/// Y.Doc's meta map, where the editor reads it, as well as the title column.
pub async fn create(
    State(s): State<AppState>,
    user: User,
    body: Option<Json<CreateDoc>>,
) -> Res<(StatusCode, Json<Value>)> {
    let title: String = body
        .map(|b| b.0.title)
        .unwrap_or_default()
        .trim()
        .chars()
        .take(200)
        .collect();
    let state = (!title.is_empty()).then(|| {
        let doc = yrs::Doc::new();
        let meta = doc.get_or_insert_map("meta");
        meta.insert(&mut doc.transact_mut(), "title", title.as_str());
        doc.transact()
            .encode_state_as_update_v1(&yrs::StateVector::default())
    });
    let id: Uuid = sqlx::query_scalar("INSERT INTO documents (user_id, title, yjs_state) VALUES ($1, COALESCE(NULLIF($2, ''), 'Untitled'), $3) RETURNING id")
        .bind(user.id)
        .bind(&title)
        .bind(state)
        .fetch_one(&s.db)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": id, "title": if title.is_empty() { "Untitled" } else { &title } })),
    ))
}

#[derive(Deserialize)]
pub struct ImportDoc {
    #[serde(default)]
    title: Option<String>,
    content_md: String,
}

/// Creates a new note from imported Markdown.
pub async fn import_md(
    State(s): State<AppState>,
    user: User,
    Json(body): Json<ImportDoc>,
) -> Res<(StatusCode, Json<Value>)> {
    let mut doc = yrs::Doc::new();
    let title = text::import_markdown(&mut doc, body.title.as_deref(), &body.content_md);
    let state = doc
        .transact()
        .encode_state_as_update_v1(&yrs::StateVector::default());
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO documents (user_id, title, yjs_state) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(user.id)
    .bind(&title)
    .bind(state)
    .fetch_one(&s.db)
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id, "title": title }))))
}

#[derive(Deserialize, Default)]
pub struct ExportQuery {
    #[serde(default)]
    format: Option<String>,
}

fn safe_filename(title: &str) -> String {
    let clean: String = title
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_') { c } else { '_' })
        .collect();
    let trimmed = clean.trim().trim_matches('_');
    if trimmed.is_empty() {
        "note".to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

/// Exports a note as Markdown (`?format=md`) or PDF (`?format=pdf`).
pub async fn export_doc(
    State(s): State<AppState>,
    user: User,
    Path(id): Path<Uuid>,
    Query(q): Query<ExportQuery>,
) -> Res<impl IntoResponse> {
    if access(&s, user.id, id).await?.is_none() {
        return Err(AppError::new(StatusCode::NOT_FOUND, "no such document"));
    }
    let doc = yrs::Doc::new();
    let update =
        <yrs::Update as yrs::updates::decoder::Decode>::decode_v1(&sync::snapshot(&s, id).await?)
            .map_err(|_| AppError::new(StatusCode::INTERNAL_SERVER_ERROR, "corrupt document"))?;
    doc.transact_mut()
        .apply_update(update)
        .map_err(|_| AppError::new(StatusCode::INTERNAL_SERVER_ERROR, "corrupt document"))?;

    let title = text::meta(&doc, "title");
    let base = safe_filename(&title);
    let fmt = q.format.as_deref().unwrap_or("md").to_ascii_lowercase();

    match fmt.as_str() {
        "pdf" => {
            let needs = pdf::collect_asset_needs(&doc);
            let mut assets = HashMap::new();
            for fid in needs.file_ids {
                if let Ok(res) = s.store.get(&StorePath::from(fid.as_str())).await {
                    if let Ok(bytes) = res.bytes().await {
                        if let Some(img) = pdf_img::decode_image(&bytes) {
                            assets.insert(fid, img);
                        }
                    }
                }
            }
            for url in needs.image_urls {
                if let Ok(resp) = s.http.get(&url).timeout(Duration::from_secs(4)).send().await {
                    if resp.status().is_success() {
                        if let Ok(bytes) = resp.bytes().await {
                            if bytes.len() <= 5 * 1024 * 1024 {
                                if let Some(img) = pdf_img::decode_image(&bytes) {
                                    assets.insert(url, img);
                                }
                            }
                        }
                    }
                }
            }
            let bytes = pdf::render_with_assets(&doc, &assets);
            Ok((
                [
                    (CONTENT_TYPE, "application/pdf".to_string()),
                    (CONTENT_DISPOSITION, format!("attachment; filename=\"{base}.pdf\"")),
                ],
                bytes,
            ))
        }
        "md" | "markdown" => {
            let (_, md) = text::export_markdown(&doc);
            Ok((
                [
                    (CONTENT_TYPE, "text/markdown; charset=utf-8".to_string()),
                    (CONTENT_DISPOSITION, format!("attachment; filename=\"{base}.md\"")),
                ],
                md.into_bytes(),
            ))
        }
        _ => Err(AppError::new(StatusCode::BAD_REQUEST, "unsupported export format (use md or pdf)")),
    }
}

pub async fn remove(
    State(s): State<AppState>,
    user: User,
    Path(id): Path<Uuid>,
) -> Res<StatusCode> {
    let r = sqlx::query("DELETE FROM documents WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user.id)
        .execute(&s.db)
        .await?;
    if r.rows_affected() > 0 {
        crate::thumbnail::delete(&s, id).await;
        Ok(StatusCode::NO_CONTENT)
    } else {
        Ok(StatusCode::NOT_FOUND)
    }
}

pub async fn owns(s: &AppState, user: Uuid, doc: Uuid) -> Res<bool> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM documents WHERE id = $1 AND user_id = $2)")
            .bind(doc)
            .bind(user)
            .fetch_one(&s.db)
            .await?,
    )
}

#[derive(Deserialize)]
pub struct McpToggle {
    enabled: bool,
}

/// FR-3.2: expose (or hide) a document to the owner's MCP clients under a stable slug.
pub async fn set_mcp(
    State(s): State<AppState>,
    user: User,
    Path(id): Path<Uuid>,
    Json(b): Json<McpToggle>,
) -> Res<Json<Value>> {
    let slug: Option<Option<String>> = if b.enabled {
        // Keep an existing slug so configured agents keep working across toggles.
        sqlx::query_scalar(
            "UPDATE documents SET mcp_exposed_slug = COALESCE(mcp_exposed_slug, $3) WHERE id = $1 AND user_id = $2 RETURNING mcp_exposed_slug",
        )
        .bind(id)
        .bind(user.id)
        .bind(crypto::new_token("doc-")[..16].to_lowercase())
        .fetch_optional(&s.db)
        .await?
    } else {
        sqlx::query_scalar("UPDATE documents SET mcp_exposed_slug = NULL WHERE id = $1 AND user_id = $2 RETURNING mcp_exposed_slug")
            .bind(id)
            .bind(user.id)
            .fetch_optional(&s.db)
            .await?
    };
    let slug = slug.ok_or_else(|| AppError::new(StatusCode::NOT_FOUND, "no such document"))?;
    Ok(Json(json!({ "mcp_exposed_slug": slug })))
}

#[derive(Deserialize)]
pub struct Tags {
    tags: Vec<String>,
}

/// Trimmed, at most 40 characters each and 20 in all, without case-insensitive duplicates.
fn clean_tags(raw: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in raw {
        let t: String = t
            .trim()
            .trim_start_matches('#')
            .chars()
            .filter(|c| !c.is_control())
            .take(40)
            .collect();
        let t = t.trim().to_string();
        if !t.is_empty() && !out.iter().any(|o| o.to_lowercase() == t.to_lowercase()) {
            out.push(t);
        }
    }
    out.truncate(20);
    out
}

/// Replaces your tags on a note you can open. Others who can open it never see them.
pub async fn set_tags(
    State(s): State<AppState>,
    user: User,
    Path(id): Path<Uuid>,
    Json(b): Json<Tags>,
) -> Res<Json<Vec<String>>> {
    if access(&s, user.id, id).await?.is_none() {
        return Err(AppError::new(StatusCode::NOT_FOUND, "no such document"));
    }
    let tags = clean_tags(b.tags);
    let mut tx = s.db.begin().await?;
    sqlx::query("DELETE FROM note_tags WHERE user_id = $1 AND doc_id = $2")
        .bind(user.id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO note_tags (user_id, doc_id, tag) SELECT $1, $2, unnest($3::TEXT[])")
        .bind(user.id)
        .bind(id)
        .bind(&tags)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(tags))
}

#[cfg(test)]
mod tests {
    #[test]
    fn tags_are_cleaned() {
        let raw = ["  Work ", "#ideas", "work", "", "a\nb", &"x".repeat(50)]
            .map(String::from)
            .to_vec();
        assert_eq!(
            super::clean_tags(raw),
            ["Work", "ideas", "ab", &"x".repeat(40)]
        );
        assert_eq!(
            super::clean_tags((0..30).map(|i| i.to_string()).collect()).len(),
            20
        );
    }
}
