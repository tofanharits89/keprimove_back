use crate::{error::AppError, state::AppState};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use chrono::{DateTime, Utc};
use shared::{normalize_tag, CreateTagRequest, TagResponse};
use sqlx::Row;
use uuid::Uuid;

pub async fn list_tags(State(state): State<AppState>) -> Result<impl IntoResponse, AppError> {
    let rows = sqlx::query(
        "SELECT id, tag_name, description, start_date, end_date, is_active, created_at FROM monitored_tags ORDER BY created_at DESC"
    )
    .fetch_all(&state.db)
    .await?;

    let mut tags = Vec::new();
    for row in rows {
        tags.push(TagResponse {
            id: row.try_get("id")?,
            tag_name: row.try_get("tag_name")?,
            description: row.try_get("description")?,
            start_date: row.try_get::<Option<chrono::NaiveDateTime>, _>("start_date")?
                .map(|dt| DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc)),
            end_date: row.try_get::<Option<chrono::NaiveDateTime>, _>("end_date")?
                .map(|dt| DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc)),
            is_active: row.try_get("is_active")?,
            created_at: DateTime::<Utc>::from_naive_utc_and_offset(
                row.try_get("created_at")?,
                Utc,
            ),
        });
    }

    Ok(Json(tags))
}

pub async fn create_tag(
    State(state): State<AppState>,
    Json(payload): Json<CreateTagRequest>,
) -> Result<impl IntoResponse, AppError> {
    let normalized = normalize_tag(&payload.tag_name);
    if normalized.len() < 2 {
        return Err(AppError::BadRequest("Tag name is too short".to_string()));
    }

    let existing = sqlx::query("SELECT id FROM monitored_tags WHERE tag_name = ?")
        .bind(&normalized)
        .fetch_optional(&state.db)
        .await?;

    if existing.is_some() {
        return Err(AppError::BadRequest(
            "Tag is already being monitored".to_string(),
        ));
    }

    let id = Uuid::new_v4().to_string();
    let now = Utc::now();

    sqlx::query(
        r#"
        INSERT INTO monitored_tags (id, tag_name, description, start_date, end_date, is_active, created_at)
        VALUES (?, ?, ?, ?, ?, TRUE, ?)
        "#,
    )
    .bind(&id)
    .bind(&normalized)
    .bind(&payload.description)
    .bind(payload.start_date.map(|dt| dt.naive_utc()))
    .bind(payload.end_date.map(|dt| dt.naive_utc()))
    .bind(now.naive_utc())
    .execute(&state.db)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(TagResponse {
            id,
            tag_name: normalized,
            description: payload.description,
            start_date: payload.start_date,
            end_date: payload.end_date,
            is_active: true,
            created_at: now,
        }),
    ))
}

pub async fn toggle_tag(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let row = sqlx::query("SELECT is_active FROM monitored_tags WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("Monitored tag not found".to_string()))?;

    let current_status: bool = row.try_get("is_active")?;
    let new_status = !current_status;

    sqlx::query("UPDATE monitored_tags SET is_active = ? WHERE id = ?")
        .bind(new_status)
        .bind(&id)
        .execute(&state.db)
        .await?;

    Ok(Json(serde_json::json!({
        "success": true,
        "id": id,
        "is_active": new_status
    })))
}
