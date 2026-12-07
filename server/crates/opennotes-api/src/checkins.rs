//! Daily Check-in blocks: mood, random reflection question, optional image, and carried-over tasks.
use crate::{AppError, AppState, Res, auth::User, docs};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

const MAX_TEXT: usize = 500;
const MAX_ANSWER: usize = 4000;

async fn ensure_access(s: &AppState, user_id: Uuid, doc_id: Uuid, write: bool) -> Res<()> {
    let role = docs::access(s, user_id, doc_id)
        .await?
        .ok_or_else(|| AppError::new(StatusCode::NOT_FOUND, "no such document"))?;
    if write && !matches!(role.as_str(), "owner" | "edit") {
        return Err(AppError::new(StatusCode::FORBIDDEN, "read-only note"));
    }
    Ok(())
}

fn parse_day(raw: &str) -> Res<NaiveDate> {
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
        .map_err(|_| AppError::new(StatusCode::BAD_REQUEST, "day must be YYYY-MM-DD"))
}

fn ensure_not_past(day: NaiveDate) -> Res<()> {
    // Allow 1 day slack for client timezones (UTC-12 to UTC+14).
    if day < Utc::now().date_naive() - Duration::days(1) {
        return Err(AppError::new(
            StatusCode::FORBIDDEN,
            "previous days cannot be edited",
        ));
    }
    Ok(())
}

async fn is_published(s: &AppState, checkin_id: Uuid, doc_id: Uuid, day: NaiveDate) -> Res<bool> {
    let published: Option<bool> = sqlx::query_scalar(
        "SELECT status = 'published' FROM checkins WHERE checkin_id = $1 AND doc_id = $2 AND day = $3",
    )
    .bind(checkin_id)
    .bind(doc_id)
    .bind(day)
    .fetch_optional(&s.db)
    .await?;
    Ok(published.unwrap_or(false))
}

fn valid_mood(color: Option<&str>) -> Res<Option<&str>> {
    match color.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(c @ ("green" | "yellow" | "red")) => Ok(Some(c)),
        Some(_) => Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "mood_color must be green, yellow, or red",
        )),
    }
}

#[derive(Deserialize)]
pub struct GetQuery {
    doc_id: Uuid,
    day: String,
}

#[derive(Serialize)]
pub struct EntryOut {
    day: NaiveDate,
    status: String,
    mood_color: Option<String>,
    mood_emoji: Option<String>,
    question: String,
    answer: String,
    image_file_id: Option<Uuid>,
    published_at: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
pub struct ItemOut {
    id: Uuid,
    kind: String,
    text: String,
    done: bool,
    planned_day: NaiveDate,
    completed_day: Option<NaiveDate>,
    position: i32,
}

#[derive(Serialize)]
pub struct HistoryOut {
    day: NaiveDate,
    status: String,
    mood_color: Option<String>,
    mood_emoji: Option<String>,
}

type ItemRow = (Uuid, String, String, bool, NaiveDate, Option<NaiveDate>, i32);

fn item_out(r: ItemRow, view_day: NaiveDate) -> ItemOut {
    let done_on_day = r.3 && r.5.map_or(true, |c| c <= view_day);
    ItemOut {
        id: r.0,
        kind: r.1,
        text: r.2,
        done: done_on_day,
        planned_day: r.4,
        completed_day: r.5,
        position: r.6,
    }
}

pub async fn get(
    State(s): State<AppState>,
    user: User,
    Path(checkin_id): Path<Uuid>,
    Query(q): Query<GetQuery>,
) -> Res<Json<Value>> {
    ensure_access(&s, user.id, q.doc_id, false).await?;
    let day = parse_day(&q.day)?;

    let entry: Option<(
        NaiveDate,
        String,
        Option<String>,
        Option<String>,
        String,
        String,
        Option<Uuid>,
        Option<DateTime<Utc>>,
    )> = sqlx::query_as(
        "SELECT day, status, mood_color, mood_emoji, question, answer, image_file_id, published_at \
         FROM checkins WHERE checkin_id = $1 AND doc_id = $2 AND day = $3",
    )
    .bind(checkin_id)
    .bind(q.doc_id)
    .bind(day)
    .fetch_optional(&s.db)
    .await?;

    let entry_out = entry.map(|e| EntryOut {
        day: e.0,
        status: e.1,
        mood_color: e.2,
        mood_emoji: e.3,
        question: e.4,
        answer: e.5,
        image_file_id: e.6,
        published_at: e.7,
    });

    let plan_rows: Vec<ItemRow> = sqlx::query_as(
        "SELECT id, kind, text, done, planned_day, completed_day, position \
         FROM checkin_items \
         WHERE checkin_id = $1 AND doc_id = $2 AND kind = 'plan' \
           AND planned_day <= $3 AND (completed_day IS NULL OR completed_day >= $3) \
         ORDER BY planned_day ASC, position ASC, created_at ASC",
    )
    .bind(checkin_id)
    .bind(q.doc_id)
    .bind(day)
    .fetch_all(&s.db)
    .await?;

    let happened_rows: Vec<ItemRow> = sqlx::query_as(
        "SELECT id, kind, text, done, planned_day, completed_day, position \
         FROM checkin_items \
         WHERE checkin_id = $1 AND doc_id = $2 \
           AND ((kind = 'happened' AND planned_day = $3) OR (kind = 'plan' AND completed_day = $3)) \
         ORDER BY position ASC, created_at ASC",
    )
    .bind(checkin_id)
    .bind(q.doc_id)
    .bind(day)
    .fetch_all(&s.db)
    .await?;

    let history_rows: Vec<(NaiveDate, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT day, status, mood_color, mood_emoji FROM checkins \
         WHERE checkin_id = $1 AND doc_id = $2 ORDER BY day DESC LIMIT 90",
    )
    .bind(checkin_id)
    .bind(q.doc_id)
    .fetch_all(&s.db)
    .await?;

    let plan_items: Vec<ItemOut> = plan_rows.into_iter().map(|r| item_out(r, day)).collect();
    let happened_items: Vec<ItemOut> = happened_rows
        .into_iter()
        .map(|r| item_out(r, day))
        .collect();
    let history: Vec<HistoryOut> = history_rows
        .into_iter()
        .map(|h| HistoryOut {
            day: h.0,
            status: h.1,
            mood_color: h.2,
            mood_emoji: h.3,
        })
        .collect();

    Ok(Json(json!({
        "entry": entry_out,
        "plan_items": plan_items,
        "happened_items": happened_items,
        "history": history,
    })))
}

#[derive(Deserialize)]
pub struct UpsertReq {
    doc_id: Uuid,
    day: String,
    mood_color: Option<String>,
    mood_emoji: Option<String>,
    question: Option<String>,
    answer: Option<String>,
    image_file_id: Option<Uuid>,
    publish: Option<bool>,
}

pub async fn upsert(
    State(s): State<AppState>,
    user: User,
    Path(checkin_id): Path<Uuid>,
    Json(b): Json<UpsertReq>,
) -> Res<Json<Value>> {
    ensure_access(&s, user.id, b.doc_id, true).await?;
    let day = parse_day(&b.day)?;
    ensure_not_past(day)?;
    if is_published(&s, checkin_id, b.doc_id, day).await? {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            "check-in for this day is already published",
        ));
    }
    let mood_color = valid_mood(b.mood_color.as_deref())?.map(String::from);
    let mood_emoji = b
        .mood_emoji
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(16).collect::<String>());
    let question = b.question.unwrap_or_default().trim().to_string();
    let answer = b.answer.unwrap_or_default().trim().to_string();
    if question.chars().count() > MAX_TEXT || answer.chars().count() > MAX_ANSWER {
        return Err(AppError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "question or answer is too long",
        ));
    }
    let publish = b.publish.unwrap_or(false);
    let status = if publish { "published" } else { "draft" };

    let row: (
        NaiveDate,
        String,
        Option<String>,
        Option<String>,
        String,
        String,
        Option<Uuid>,
        Option<DateTime<Utc>>,
    ) = sqlx::query_as(
        "INSERT INTO checkins (checkin_id, doc_id, user_id, day, status, mood_color, mood_emoji, question, answer, image_file_id, published_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, CASE WHEN $5 = 'published' THEN NOW() ELSE NULL END) \
         ON CONFLICT (checkin_id, day) DO UPDATE SET \
           status = CASE WHEN $5 = 'published' THEN 'published' ELSE checkins.status END, \
           mood_color = EXCLUDED.mood_color, \
           mood_emoji = EXCLUDED.mood_emoji, \
           question = EXCLUDED.question, \
           answer = EXCLUDED.answer, \
           image_file_id = EXCLUDED.image_file_id, \
           published_at = CASE WHEN $5 = 'published' THEN COALESCE(checkins.published_at, NOW()) ELSE checkins.published_at END, \
           updated_at = NOW() \
         RETURNING day, status, mood_color, mood_emoji, question, answer, image_file_id, published_at",
    )
    .bind(checkin_id)
    .bind(b.doc_id)
    .bind(user.id)
    .bind(day)
    .bind(status)
    .bind(mood_color)
    .bind(mood_emoji)
    .bind(question)
    .bind(answer)
    .bind(b.image_file_id)
    .fetch_one(&s.db)
    .await?;

    Ok(Json(json!({
        "entry": EntryOut {
            day: row.0,
            status: row.1,
            mood_color: row.2,
            mood_emoji: row.3,
            question: row.4,
            answer: row.5,
            image_file_id: row.6,
            published_at: row.7,
        }
    })))
}

#[derive(Deserialize)]
pub struct CreateItemReq {
    doc_id: Uuid,
    day: String,
    kind: String,
    text: String,
}

pub async fn create_item(
    State(s): State<AppState>,
    user: User,
    Path(checkin_id): Path<Uuid>,
    Json(b): Json<CreateItemReq>,
) -> Res<Json<Value>> {
    ensure_access(&s, user.id, b.doc_id, true).await?;
    let day = parse_day(&b.day)?;
    ensure_not_past(day)?;
    if is_published(&s, checkin_id, b.doc_id, day).await? {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            "cannot add items after publishing",
        ));
    }
    let kind = match b.kind.as_str() {
        "plan" | "happened" => b.kind.as_str(),
        _ => {
            return Err(AppError::new(
                StatusCode::BAD_REQUEST,
                "kind must be plan or happened",
            ));
        }
    };
    let text = b.text.trim();
    if text.is_empty() || text.chars().count() > MAX_TEXT {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "item text must be 1 to 500 characters",
        ));
    }
    let done = kind == "happened";
    let completed_day = done.then_some(day);
    let pos: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM checkin_items WHERE checkin_id = $1 AND kind = $2",
    )
    .bind(checkin_id)
    .bind(kind)
    .fetch_one(&s.db)
    .await?;

    let row: ItemRow = sqlx::query_as(
        "INSERT INTO checkin_items (checkin_id, doc_id, user_id, kind, text, done, planned_day, completed_day, position) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
         RETURNING id, kind, text, done, planned_day, completed_day, position",
    )
    .bind(checkin_id)
    .bind(b.doc_id)
    .bind(user.id)
    .bind(kind)
    .bind(text)
    .bind(done)
    .bind(day)
    .bind(completed_day)
    .bind(pos)
    .fetch_one(&s.db)
    .await?;

    Ok(Json(json!({ "item": item_out(row, day) })))
}

#[derive(Deserialize)]
pub struct PatchItemReq {
    doc_id: Uuid,
    day: String,
    done: Option<bool>,
    text: Option<String>,
}

pub async fn patch_item(
    State(s): State<AppState>,
    user: User,
    Path((checkin_id, item_id)): Path<(Uuid, Uuid)>,
    Json(b): Json<PatchItemReq>,
) -> Res<Json<Value>> {
    ensure_access(&s, user.id, b.doc_id, true).await?;
    let day = parse_day(&b.day)?;
    ensure_not_past(day)?;
    let published = is_published(&s, checkin_id, b.doc_id, day).await?;
    if published && b.text.is_some() {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            "cannot edit item text after publishing",
        ));
    }
    if let Some(ref t) = b.text {
        let trimmed = t.trim();
        if trimmed.is_empty() || trimmed.chars().count() > MAX_TEXT {
            return Err(AppError::new(
                StatusCode::BAD_REQUEST,
                "item text must be 1 to 500 characters",
            ));
        }
    }
    let completed_day_opt = b.done.map(|d| if d { Some(day) } else { None });
    let row: Option<ItemRow> = sqlx::query_as(
        "UPDATE checkin_items SET \
           done = COALESCE($4, done), \
           completed_day = CASE WHEN $4 IS NULL THEN completed_day ELSE $5 END, \
           text = COALESCE(NULLIF(TRIM($6), ''), text), \
           updated_at = NOW() \
         WHERE id = $1 AND checkin_id = $2 AND doc_id = $3 AND (NOT $7 OR kind = 'plan') \
         RETURNING id, kind, text, done, planned_day, completed_day, position",
    )
    .bind(item_id)
    .bind(checkin_id)
    .bind(b.doc_id)
    .bind(b.done)
    .bind(completed_day_opt.flatten())
    .bind(b.text)
    .bind(published)
    .fetch_optional(&s.db)
    .await?;

    let row = row.ok_or_else(|| AppError::new(StatusCode::NOT_FOUND, "no such item"))?;
    Ok(Json(json!({ "item": item_out(row, day) })))
}

#[derive(Deserialize)]
pub struct DeleteItemQuery {
    doc_id: Uuid,
    day: String,
}

pub async fn delete_item(
    State(s): State<AppState>,
    user: User,
    Path((checkin_id, item_id)): Path<(Uuid, Uuid)>,
    Query(q): Query<DeleteItemQuery>,
) -> Res<StatusCode> {
    ensure_access(&s, user.id, q.doc_id, true).await?;
    let day = parse_day(&q.day)?;
    ensure_not_past(day)?;
    if is_published(&s, checkin_id, q.doc_id, day).await? {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            "cannot delete items after publishing",
        ));
    }
    let res = sqlx::query(
        "DELETE FROM checkin_items WHERE id = $1 AND checkin_id = $2 AND doc_id = $3",
    )
    .bind(item_id)
    .bind(checkin_id)
    .bind(q.doc_id)
    .execute(&s.db)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::new(StatusCode::NOT_FOUND, "no such item"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_day_and_mood() {
        assert!(parse_day("2026-12-07").is_ok());
        assert!(parse_day("not-a-date").is_err());
        assert_eq!(valid_mood(Some("green")).unwrap(), Some("green"));
        assert_eq!(valid_mood(Some("")).unwrap(), None);
        assert!(valid_mood(Some("purple")).is_err());
    }
}
