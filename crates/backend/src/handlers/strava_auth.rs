use crate::{
    error::AppError,
    services::strava_service::StravaService,
    state::AppState,
};
use axum::{
    extract::{Query, State},
    response::{IntoResponse, Redirect},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use shared::Athlete;
use sqlx::Row;

#[derive(Deserialize)]
pub struct ConnectQuery {
    pub athlete_id: Option<String>,
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

/// Redirects athlete to Strava OAuth consent screen.
/// Passes `athlete_id` via OAuth `state` so the callback updates the logged-in athlete's row.
pub async fn connect_strava(
    State(state): State<AppState>,
    Query(query): Query<ConnectQuery>,
) -> impl IntoResponse {
    let mut auth_url = format!(
        "https://www.strava.com/oauth/authorize?client_id={}&response_type=code&redirect_uri={}&scope=read,activity:read_all&approval_prompt=auto",
        state.config.strava_client_id,
        urlencoding::encode(&state.config.strava_redirect_uri)
    );

    if let Some(athlete_id) = query.athlete_id.as_deref().filter(|s| !s.trim().is_empty()) {
        auth_url.push_str("&state=");
        auth_url.push_str(&urlencoding::encode(athlete_id.trim()));
    }

    Redirect::to(&auth_url)
}

/// Receives OAuth callback authorization code from Strava, links tokens to the athlete,
/// spawns background historical sync, and redirects to the frontend `/connect/success` page.
pub async fn strava_callback(
    State(state): State<AppState>,
    Query(query): Query<CallbackQuery>,
) -> Result<impl IntoResponse, AppError> {
    let frontend_base = state.config.frontend_url.trim_end_matches('/');

    if let Some(error) = query.error {
        let redirect_err = format!(
            "{}/connect?error={}",
            frontend_base,
            urlencoding::encode(&error)
        );
        return Ok(Redirect::to(&redirect_err));
    }

    let code = query
        .code
        .ok_or_else(|| AppError::BadRequest("Missing authorization code".to_string()))?;

    let target_athlete_id = query
        .state
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    // Exchange code for tokens
    let token_data = StravaService::exchange_code(&state, &code).await?;

    // Upsert / link Strava account to athlete row in MySQL
    let athlete_id = StravaService::upsert_athlete(&state, &token_data, target_athlete_id).await?;

    // Fetch the updated athlete record
    let row = sqlx::query(
        "SELECT id, strava_athlete_id, full_name, email, password_hash, is_verified, verification_token, profile_picture_url, access_token, refresh_token, token_expires_at, is_active, created_at FROM athletes WHERE id = ?"
    )
    .bind(&athlete_id)
    .fetch_one(&state.db)
    .await?;

    let token_expires_at: Option<chrono::NaiveDateTime> = row.try_get("token_expires_at")?;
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

    // Build frontend redirect URL with athlete identity so frontend preserves logged-in badge
    let success_url = format!(
        "{}/connect/success?athlete_id={}&name={}&email={}",
        frontend_base,
        urlencoding::encode(&athlete.id),
        urlencoding::encode(&athlete.full_name),
        urlencoding::encode(athlete.email.as_deref().unwrap_or(""))
    );

    // Spawn background task for initial historical sync (up to 30 recent activities)
    let state_clone = state.clone();
    tokio::spawn(async move {
        tracing::info!(
            "Starting initial activity sync for athlete: {}",
            athlete.full_name
        );
        match StravaService::sync_recent_activities(&state_clone, &athlete, 30).await {
            Ok(count) => tracing::info!(
                "Initial sync complete for {}. Matched {} activities.",
                athlete.full_name,
                count
            ),
            Err(e) => tracing::error!(
                "Initial sync failed for {}: {:?}",
                athlete.full_name,
                e
            ),
        }
    });

    // Redirect cleanly to frontend confirmation page
    Ok(Redirect::to(&success_url))
}
