use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

// --- Admin Auth DTOs ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub full_name: String,
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthResponse {
    pub success: bool,
    pub message: String,
    pub user: Option<UserProfileResponse>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfileResponse {
    pub id: String,
    pub full_name: String,
    pub email: String,
    pub role: String, // "admin" or "athlete"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyEmailResponse {
    pub success: bool,
    pub message: String,
}

// --- Tag Management DTOs ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateTagRequest {
    pub tag_name: String,
    pub description: Option<String>,
    pub start_date: Option<DateTime<Utc>>,
    pub end_date: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateTagRequest {
    pub description: Option<String>,
    pub start_date: Option<DateTime<Utc>>,
    pub end_date: Option<DateTime<Utc>>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagResponse {
    pub id: String,
    pub tag_name: String,
    pub description: Option<String>,
    pub start_date: Option<DateTime<Utc>>,
    pub end_date: Option<DateTime<Utc>>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

// --- Athlete DTOs ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AthleteResponse {
    pub id: String,
    pub strava_athlete_id: Option<i64>,
    pub full_name: String,
    pub email: Option<String>,
    pub is_verified: bool,
    pub profile_picture_url: Option<String>,
    pub token_expires_at: Option<DateTime<Utc>>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

// --- Dashboard & Analytics DTOs ---

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DashboardSummary {
    pub total_active_athletes: i64,
    pub total_validated_activities: i64,
    pub total_distance_km: f64,
    pub total_moving_hours: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityListItem {
    pub id: String,
    pub strava_activity_id: i64,
    pub athlete_name: String,
    pub athlete_picture: Option<String>,
    pub matched_tag_name: String,
    pub name: String,
    pub description: Option<String>,
    pub activity_type: String,
    pub distance_km: f64,
    pub moving_time_seconds: i32,
    pub pace_formatted: String,
    pub total_elevation_gain: f64,
    pub start_date_local: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaderboardEntry {
    pub rank: usize,
    pub athlete_id: String,
    pub athlete_name: String,
    pub profile_picture_url: Option<String>,
    pub total_distance_km: f64,
    pub activity_count: i64,
    pub total_moving_hours: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DashboardFilterQuery {
    pub tag_id: Option<String>,
    pub sport_type: Option<String>,
    pub month: Option<String>, // Format "YYYY-MM" (e.g., "2026-11") or "all"
    pub start_date: Option<DateTime<Utc>>,
    pub end_date: Option<DateTime<Utc>>,
}

// --- Strava API & Webhook DTOs ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StravaTokenResponse {
    pub token_type: String,
    pub access_token: String,
    pub expires_at: i64,
    pub expires_in: i64,
    pub refresh_token: String,
    pub athlete: Option<StravaAthleteSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StravaAthleteSummary {
    pub id: i64,
    pub username: Option<String>,
    pub firstname: Option<String>,
    pub lastname: Option<String>,
    pub profile_medium: Option<String>,
    pub profile: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StravaWebhookVerificationQuery {
    #[serde(rename = "hub.mode")]
    pub hub_mode: String,
    #[serde(rename = "hub.verify_token")]
    pub hub_verify_token: String,
    #[serde(rename = "hub.challenge")]
    pub hub_challenge: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StravaWebhookChallengeResponse {
    #[serde(rename = "hub.challenge")]
    pub hub_challenge: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StravaWebhookEvent {
    pub object_type: String, // "activity" or "athlete"
    pub object_id: i64,      // activity_id or athlete_id
    pub aspect_type: String, // "create", "update", "delete"
    pub owner_id: i64,       // athlete_id
    pub subscription_id: i64,
    pub event_time: i64,
    #[serde(default)]
    pub updates: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StravaSummaryActivity {
    pub id: i64,
    pub name: String,
    pub distance: f64,
    pub moving_time: i32,
    pub elapsed_time: i32,
    pub total_elevation_gain: Option<f64>,
    #[serde(rename = "type")]
    pub activity_type: Option<String>,
    pub sport_type: Option<String>,
    pub start_date_local: String,
    pub description: Option<String>,
}
