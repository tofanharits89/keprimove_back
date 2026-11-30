use crate::{
    error::AppError,
    services::strava_service::StravaService,
    state::AppState,
};
use axum::{
    extract::{Path, State},
    response::IntoResponse,
    Json,
};
use chrono::{DateTime, NaiveDateTime, Utc};
use shared::{Athlete, AthleteResponse};
use sqlx::Row;

pub async fn list_athletes(State(state): State<AppState>) -> Result<impl IntoResponse, AppError> {
    let rows = sqlx::query(
        "SELECT id, strava_athlete_id, full_name, email, is_verified, profile_picture_url, token_expires_at, is_active, created_at FROM athletes ORDER BY created_at DESC"
    )
    .fetch_all(&state.db)
    .await?;

    let mut athletes = Vec::new();
    for row in rows {
        let token_expires_at: Option<NaiveDateTime> = row.try_get("token_expires_at")?;
        athletes.push(AthleteResponse {
            id: row.try_get("id")?,
            strava_athlete_id: row.try_get("strava_athlete_id")?,
            full_name: row.try_get("full_name")?,
            email: row.try_get("email")?,
            is_verified: row.try_get("is_verified")?,
            profile_picture_url: row.try_get("profile_picture_url")?,
            token_expires_at: token_expires_at
                .map(|dt| DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc)),
            is_active: row.try_get("is_active")?,
            created_at: DateTime::<Utc>::from_naive_utc_and_offset(
                row.try_get("created_at")?,
                Utc,
            ),
        });
    }

    Ok(Json(athletes))
}

pub async fn sync_athlete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let row = sqlx::query(
        "SELECT id, strava_athlete_id, full_name, email, password_hash, is_verified, verification_token, profile_picture_url, access_token, refresh_token, token_expires_at, is_active, created_at FROM athletes WHERE id = ?"
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Athlete not found".to_string()))?;

    let token_expires_at: Option<NaiveDateTime> = row.try_get("token_expires_at")?;
    let athlete = Athlete {
        id: row.try_get("id")?,
        strava_athlete_id: row.try_get("strava_athlete_id")?,
        full_name: row.try_get("full_name")?,
        email: row.try_get("email")?,
        password_hash: row.try_get("password_hash")?,
        is_verified: row.try_get("is_verified")?,
        verification_token: row.try_get("verification_token")?,
        profile_picture_url: row.try_get("profile_picture_url")?,
        access_token: row.try_get("access_token")?,
        refresh_token: row.try_get("refresh_token")?,
        token_expires_at: token_expires_at
            .map(|dt| DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc)),
        is_active: row.try_get("is_active")?,
        created_at: DateTime::<Utc>::from_naive_utc_and_offset(
            row.try_get("created_at")?,
            Utc,
        ),
    };

    let matched = StravaService::sync_recent_activities(&state, &athlete, 30).await?;

    Ok(Json(serde_json::json!({
        "success": true,
        "message": format!("Sinkronisasi selesai untuk {}. Ditemukan {} aktivitas yang cocok dengan tagar aktif.", athlete.full_name, matched),
        "matched_count": matched
    })))
}

/// Syncs recent 30 activities for ALL active Strava-connected athletes
pub async fn sync_all_athletes(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, AppError> {
    let rows = sqlx::query(
        "SELECT id, strava_athlete_id, full_name, email, password_hash, is_verified, verification_token, profile_picture_url, access_token, refresh_token, token_expires_at, is_active, created_at FROM athletes WHERE is_active = TRUE AND strava_athlete_id IS NOT NULL AND access_token IS NOT NULL"
    )
    .fetch_all(&state.db)
    .await?;

    let mut synced_athletes = 0usize;
    let mut total_matched = 0usize;

    for row in rows {
        let token_expires_at: Option<NaiveDateTime> = row.try_get("token_expires_at")?;
        let athlete = Athlete {
            id: row.try_get("id")?,
            strava_athlete_id: row.try_get("strava_athlete_id")?,
            full_name: row.try_get("full_name")?,
            email: row.try_get("email")?,
            password_hash: row.try_get("password_hash")?,
            is_verified: row.try_get("is_verified")?,
            verification_token: row.try_get("verification_token")?,
            profile_picture_url: row.try_get("profile_picture_url")?,
            access_token: row.try_get("access_token")?,
            refresh_token: row.try_get("refresh_token")?,
            token_expires_at: token_expires_at
                .map(|dt| DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc)),
            is_active: row.try_get("is_active")?,
            created_at: DateTime::<Utc>::from_naive_utc_and_offset(
                row.try_get("created_at")?,
                Utc,
            ),
        };

        match StravaService::sync_recent_activities(&state, &athlete, 30).await {
            Ok(matched) => {
                synced_athletes += 1;
                total_matched += matched;
            }
            Err(e) => {
                tracing::error!("Failed to sync athlete {}: {:?}", athlete.full_name, e);
            }
        }
    }

    Ok(Json(serde_json::json!({
        "success": true,
        "message": format!("Berhasil tarik data dari {} peserta Strava. Total {} aktivitas cocok tersimpan.", synced_athletes, total_matched),
        "synced_athletes": synced_athletes,
        "matched_count": total_matched
    })))
}
