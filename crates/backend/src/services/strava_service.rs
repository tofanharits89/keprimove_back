use crate::{error::AppError, state::AppState};
use chrono::{DateTime, Duration, Utc};
use shared::{
    contains_tag, Athlete, MonitoredTag, StravaSummaryActivity, StravaTokenResponse,
};
use sqlx::Row;
use uuid::Uuid;

pub struct StravaService;

impl StravaService {
    /// Exchanges authorization code from Strava callback for tokens & athlete profile
    pub async fn exchange_code(
        state: &AppState,
        code: &str,
    ) -> Result<StravaTokenResponse, AppError> {
        let params = [
            ("client_id", state.config.strava_client_id.as_str()),
            ("client_secret", state.config.strava_client_secret.as_str()),
            ("code", code),
            ("grant_type", "authorization_code"),
        ];

        let response = state
            .http_client
            .post("https://www.strava.com/oauth/token")
            .form(&params)
            .send()
            .await?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(AppError::StravaApi(format!(
                "OAuth token exchange failed: {}",
                error_text
            )));
        }

        let token_data = response.json::<StravaTokenResponse>().await.map_err(|e| {
            AppError::StravaApi(format!("Failed to parse token response: {}", e))
        })?;

        Ok(token_data)
    }

    /// Checks if athlete token is expired (or expires within 5 minutes) and refreshes it in DB
    pub async fn ensure_valid_token(
        state: &AppState,
        athlete: &Athlete,
    ) -> Result<String, AppError> {
        let access_token = athlete.access_token.as_deref().ok_or_else(|| {
            AppError::BadRequest("Athlete has not connected their Strava account yet".to_string())
        })?;
        let refresh_token = athlete.refresh_token.as_deref().ok_or_else(|| {
            AppError::BadRequest("Athlete refresh token is missing".to_string())
        })?;
        let token_expires_at = athlete.token_expires_at.ok_or_else(|| {
            AppError::BadRequest("Athlete token expiry is missing".to_string())
        })?;

        let now = Utc::now();
        let refresh_threshold = token_expires_at - Duration::minutes(5);

        if now < refresh_threshold {
            return Ok(access_token.to_string());
        }

        tracing::info!(
            "Refreshing expired Strava token for athlete ID: {:?}",
            athlete.strava_athlete_id
        );

        let params = [
            ("client_id", state.config.strava_client_id.as_str()),
            ("client_secret", state.config.strava_client_secret.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ];

        let response = state
            .http_client
            .post("https://www.strava.com/oauth/token")
            .form(&params)
            .send()
            .await?;

        if !response.status().is_success() {
            let err_body = response.text().await.unwrap_or_default();
            return Err(AppError::StravaApi(format!(
                "Token refresh request failed: {}",
                err_body
            )));
        }

        let token_data = response.json::<StravaTokenResponse>().await.map_err(|e| {
            AppError::StravaApi(format!("Failed to parse refreshed token response: {}", e))
        })?;

        let expires_at = DateTime::from_timestamp(token_data.expires_at, 0)
            .unwrap_or_else(|| Utc::now() + Duration::hours(6));

        // Update database with new access and refresh token
        sqlx::query(
            r#"
            UPDATE athletes
            SET access_token = ?, refresh_token = ?, token_expires_at = ?
            WHERE id = ?
            "#,
        )
        .bind(&token_data.access_token)
        .bind(&token_data.refresh_token)
        .bind(expires_at.naive_utc())
        .bind(&athlete.id)
        .execute(&state.db)
        .await?;

        Ok(token_data.access_token)
    }

    /// Upserts athlete record from Strava token exchange response.
    /// If `target_athlete_id` is provided (from OAuth `state`), links Strava credentials directly
    /// to that registered athlete row instead of creating a duplicate row.
    pub async fn upsert_athlete(
        state: &AppState,
        token_data: &StravaTokenResponse,
        target_athlete_id: Option<&str>,
    ) -> Result<String, AppError> {
        let strava_athlete = token_data.athlete.as_ref().ok_or_else(|| {
            AppError::StravaApi("No athlete profile returned in token response".to_string())
        })?;

        let first = strava_athlete.firstname.as_deref().unwrap_or("");
        let last = strava_athlete.lastname.as_deref().unwrap_or("");
        let full_name = format!("{} {}", first, last).trim().to_string();
        let full_name = if full_name.is_empty() {
            format!("Athlete #{}", strava_athlete.id)
        } else {
            full_name
        };

        let profile_pic = strava_athlete
            .profile_medium
            .clone()
            .or_else(|| strava_athlete.profile.clone());

        let expires_at = DateTime::from_timestamp(token_data.expires_at, 0)
            .unwrap_or_else(|| Utc::now() + Duration::hours(6));

        // Case 1: Logged-in athlete connecting Strava via OAuth `state`
        if let Some(target_id) = target_athlete_id {
            let target_exists = sqlx::query("SELECT id FROM athletes WHERE id = ?")
                .bind(target_id)
                .fetch_optional(&state.db)
                .await?;

            if target_exists.is_some() {
                // Check if another row already holds this strava_athlete_id
                if let Some(dup_row) = sqlx::query(
                    "SELECT id, email FROM athletes WHERE strava_athlete_id = ? AND id != ?",
                )
                .bind(strava_athlete.id)
                .bind(target_id)
                .fetch_optional(&state.db)
                .await?
                {
                    let dup_id: String = dup_row.try_get("id")?;
                    let dup_email: Option<String> = dup_row.try_get("email")?;

                    if dup_email.is_none() {
                        // Orphan OAuth-only row: migrate any activities then remove duplicate row
                        let _ = sqlx::query(
                            "UPDATE activities SET athlete_id = ? WHERE athlete_id = ?",
                        )
                        .bind(target_id)
                        .bind(&dup_id)
                        .execute(&state.db)
                        .await;

                        sqlx::query("DELETE FROM athletes WHERE id = ?")
                            .bind(&dup_id)
                            .execute(&state.db)
                            .await?;
                    } else {
                        return Err(AppError::BadRequest(
                            "Akun Strava ini sudah terhubung dengan akun peserta lain."
                                .to_string(),
                        ));
                    }
                }

                sqlx::query(
                    r#"
                    UPDATE athletes
                    SET strava_athlete_id = ?, profile_picture_url = ?, access_token = ?,
                        refresh_token = ?, token_expires_at = ?, is_active = TRUE
                    WHERE id = ?
                    "#,
                )
                .bind(strava_athlete.id)
                .bind(&profile_pic)
                .bind(&token_data.access_token)
                .bind(&token_data.refresh_token)
                .bind(expires_at.naive_utc())
                .bind(target_id)
                .execute(&state.db)
                .await?;

                return Ok(target_id.to_string());
            }
        }

        // Case 2: OAuth-only flow (no logged-in athlete `state`)
        let existing = sqlx::query("SELECT id FROM athletes WHERE strava_athlete_id = ?")
            .bind(strava_athlete.id)
            .fetch_optional(&state.db)
            .await?;

        if let Some(row) = existing {
            let id: String = row.try_get("id")?;
            sqlx::query(
                r#"
                UPDATE athletes
                SET full_name = ?, profile_picture_url = ?, access_token = ?,
                    refresh_token = ?, token_expires_at = ?, is_active = TRUE
                WHERE id = ?
                "#,
            )
            .bind(&full_name)
            .bind(&profile_pic)
            .bind(&token_data.access_token)
            .bind(&token_data.refresh_token)
            .bind(expires_at.naive_utc())
            .bind(&id)
            .execute(&state.db)
            .await?;

            Ok(id)
        } else {
            let id = Uuid::new_v4().to_string();
            sqlx::query(
                r#"
                INSERT INTO athletes (
                    id, strava_athlete_id, full_name, profile_picture_url,
                    access_token, refresh_token, token_expires_at, is_verified, is_active
                ) VALUES (?, ?, ?, ?, ?, ?, ?, TRUE, TRUE)
                "#,
            )
            .bind(&id)
            .bind(strava_athlete.id)
            .bind(&full_name)
            .bind(&profile_pic)
            .bind(&token_data.access_token)
            .bind(&token_data.refresh_token)
            .bind(expires_at.naive_utc())
            .execute(&state.db)
            .await?;

            Ok(id)
        }
    }

    /// Fetches detailed activity to inspect full description if tag is not found in name
    pub async fn fetch_activity_details(
        state: &AppState,
        access_token: &str,
        activity_id: i64,
    ) -> Result<StravaSummaryActivity, AppError> {
        let url = format!("https://www.strava.com/api/v3/activities/{}", activity_id);
        let response = state
            .http_client
            .get(&url)
            .bearer_auth(access_token)
            .send()
            .await?;

        if !response.status().is_success() {
            let err_body = response.text().await.unwrap_or_default();
            return Err(AppError::StravaApi(format!(
                "Failed to fetch activity {}: {}",
                activity_id, err_body
            )));
        }

        let activity = response
            .json::<StravaSummaryActivity>()
            .await
            .map_err(|e| AppError::StravaApi(format!("Failed to parse activity: {}", e)))?;

        Ok(activity)
    }

    /// Process and filter an activity against active monitored tags
    pub async fn process_activity(
        state: &AppState,
        athlete: &Athlete,
        mut activity: StravaSummaryActivity,
    ) -> Result<bool, AppError> {
        // Load all active tags
        let rows = sqlx::query(
            "SELECT id, tag_name, description, start_date, end_date, is_active, created_at FROM monitored_tags WHERE is_active = TRUE",
        )
        .fetch_all(&state.db)
        .await?;

        let mut active_tags = Vec::new();
        for row in rows {
            active_tags.push(MonitoredTag {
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

        if active_tags.is_empty() {
            return Ok(false);
        }

        // If tag is not found in name and description is None, fetch detailed activity
        let mut matched_tag_id = None;
        for tag in &active_tags {
            if contains_tag(&activity.name, &tag.tag_name) {
                matched_tag_id = Some(tag.id.clone());
                break;
            }
        }

        if matched_tag_id.is_none() && activity.description.is_none() {
            let token = Self::ensure_valid_token(state, athlete).await?;
            if let Ok(detailed) = Self::fetch_activity_details(state, &token, activity.id).await {
                activity.description = detailed.description;
            }
        }

        if matched_tag_id.is_none() {
            if let Some(desc) = &activity.description {
                for tag in &active_tags {
                    if contains_tag(desc, &tag.tag_name) {
                        matched_tag_id = Some(tag.id.clone());
                        break;
                    }
                }
            }
        }

        let tag_id = match matched_tag_id {
            Some(id) => id,
            None => return Ok(false), // No match, ignored
        };

        let activity_type = activity
            .sport_type
            .or(activity.activity_type)
            .unwrap_or_else(|| "Workout".to_string());

        let start_date_parsed = chrono::DateTime::parse_from_rfc3339(&activity.start_date_local)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now());

        let new_id = Uuid::new_v4().to_string();

        // Upsert into activities table
        sqlx::query(
            r#"
            INSERT INTO activities (
                id, strava_activity_id, athlete_id, matched_tag_id, name,
                description, activity_type, distance_meters, moving_time_seconds,
                elapsed_time_seconds, total_elevation_gain, start_date_local
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON DUPLICATE KEY UPDATE
                name = VALUES(name),
                description = VALUES(description),
                distance_meters = VALUES(distance_meters),
                moving_time_seconds = VALUES(moving_time_seconds),
                elapsed_time_seconds = VALUES(elapsed_time_seconds),
                total_elevation_gain = VALUES(total_elevation_gain),
                matched_tag_id = VALUES(matched_tag_id)
            "#,
        )
        .bind(&new_id)
        .bind(activity.id)
        .bind(&athlete.id)
        .bind(&tag_id)
        .bind(&activity.name)
        .bind(&activity.description)
        .bind(&activity_type)
        .bind(activity.distance)
        .bind(activity.moving_time)
        .bind(activity.elapsed_time)
        .bind(activity.total_elevation_gain.unwrap_or(0.0))
        .bind(start_date_parsed.naive_utc())
        .execute(&state.db)
        .await?;

        tracing::info!(
            "Saved matched activity '{}' ({}) for athlete {}",
            activity.name,
            activity.id,
            athlete.full_name
        );

        Ok(true)
    }

    /// Sync recent activities (historical sync) for a given athlete
    pub async fn sync_recent_activities(
        state: &AppState,
        athlete: &Athlete,
        per_page: u32,
    ) -> Result<usize, AppError> {
        let token = Self::ensure_valid_token(state, athlete).await?;
        let url = format!(
            "https://www.strava.com/api/v3/athlete/activities?per_page={}",
            per_page
        );

        let response = state
            .http_client
            .get(&url)
            .bearer_auth(&token)
            .send()
            .await?;

        if !response.status().is_success() {
            let err_body = response.text().await.unwrap_or_default();
            return Err(AppError::StravaApi(format!(
                "Failed to fetch athlete activities: {}",
                err_body
            )));
        }

        let activities = response
            .json::<Vec<StravaSummaryActivity>>()
            .await
            .map_err(|e| AppError::StravaApi(format!("Failed to parse activities list: {}", e)))?;

        let mut matched_count = 0;
        for act in activities {
            if let Ok(matched) = Self::process_activity(state, athlete, act).await {
                if matched {
                    matched_count += 1;
                }
            }
        }

        Ok(matched_count)
    }
}
