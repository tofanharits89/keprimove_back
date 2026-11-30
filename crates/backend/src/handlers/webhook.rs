use crate::{
    error::AppError,
    services::strava_service::StravaService,
    state::AppState,
};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use chrono::{DateTime, Utc};
use shared::{
    Athlete, StravaWebhookChallengeResponse, StravaWebhookEvent,
    StravaWebhookVerificationQuery,
};
use sqlx::Row;

/// GET handler for Strava Webhook subscription verification
pub async fn verify_webhook(
    State(state): State<AppState>,
    Query(params): Query<StravaWebhookVerificationQuery>,
) -> Result<impl IntoResponse, AppError> {
    tracing::info!("Received Strava webhook subscription verification request");

    if params.hub_mode == "subscribe"
        && params.hub_verify_token == state.config.strava_webhook_verify_token
    {
        tracing::info!("Strava webhook verified successfully");
        Ok(Json(StravaWebhookChallengeResponse {
            hub_challenge: params.hub_challenge,
        }))
    } else {
        tracing::warn!("Strava webhook verification token mismatch");
        Err(AppError::Unauthorized(
            "Invalid webhook verification token".to_string(),
        ))
    }
}

/// POST handler for incoming Strava Webhook events
pub async fn handle_event(
    State(state): State<AppState>,
    Json(event): Json<StravaWebhookEvent>,
) -> impl IntoResponse {
    tracing::info!(
        "Strava webhook event received: object_type={}, aspect_type={}, object_id={}, owner_id={}",
        event.object_type,
        event.aspect_type,
        event.object_id,
        event.owner_id
    );

    // Only process activity create/update events
    if event.object_type == "activity"
        && (event.aspect_type == "create" || event.aspect_type == "update")
    {
        let state_clone = state.clone();
        let activity_id = event.object_id;
        let owner_athlete_id = event.owner_id;

        // Process asynchronously in background to ensure webhook responds in < 2 seconds
        tokio::spawn(async move {
            let athlete_row = sqlx::query(
                "SELECT id, strava_athlete_id, full_name, email, password_hash, is_verified, verification_token, profile_picture_url, access_token, refresh_token, token_expires_at, is_active, created_at FROM athletes WHERE strava_athlete_id = ? AND is_active = TRUE"
            )
            .bind(owner_athlete_id)
            .fetch_optional(&state_clone.db)
            .await;

            match athlete_row {
                Ok(Some(row)) => {
                    let athlete_res = (|| -> Result<Athlete, sqlx::Error> {
                        let token_expires_at: Option<chrono::NaiveDateTime> =
                            row.try_get("token_expires_at")?;
                        Ok(Athlete {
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
                        })
                    })();

                    if let Ok(athlete) = athlete_res {
                        match StravaService::ensure_valid_token(&state_clone, &athlete).await {
                            Ok(token) => {
                                match StravaService::fetch_activity_details(
                                    &state_clone,
                                    &token,
                                    activity_id,
                                )
                                .await
                                {
                                    Ok(activity) => {
                                        let _ = StravaService::process_activity(
                                            &state_clone,
                                            &athlete,
                                            activity,
                                        )
                                        .await;
                                    }
                                    Err(e) => tracing::error!(
                                        "Failed to fetch activity {}: {:?}",
                                        activity_id,
                                        e
                                    ),
                                }
                            }
                            Err(e) => tracing::error!(
                                "Failed to refresh token for athlete {}: {:?}",
                                owner_athlete_id,
                                e
                            ),
                        }
                    }
                }
                Ok(None) => {
                    tracing::warn!(
                        "Athlete with Strava ID {} not found or inactive",
                        owner_athlete_id
                    );
                }
                Err(e) => {
                    tracing::error!("Database lookup error in webhook worker: {:?}", e);
                }
            }
        });
    }

    // Always immediately return 200 OK to Strava
    StatusCode::OK
}
