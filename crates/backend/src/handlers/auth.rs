use crate::{
    error::AppError,
    services::{
        auth_service::{hash_password, verify_password},
        email_service::EmailService,
    },
    state::AppState,
};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::Deserialize;
use shared::{
    AuthResponse, LoginRequest, RegisterRequest, UserProfileResponse, VerifyEmailResponse,
};
use sqlx::Row;
use tower_cookies::{Cookie, Cookies};
use uuid::Uuid;

const SESSION_COOKIE_NAME: &str = "user_session";

#[derive(Deserialize)]
pub struct VerifyEmailQuery {
    pub token: String,
}

/// Registers a new user into the `athletes` table (NOT `admins`) and sends an email verification link.
pub async fn register(
    State(state): State<AppState>,
    Json(payload): Json<RegisterRequest>,
) -> Result<impl IntoResponse, AppError> {
    let full_name = payload.full_name.trim().to_string();
    let email = payload.email.trim().to_lowercase();

    if full_name.is_empty() {
        return Err(AppError::BadRequest("Nama lengkap wajib diisi".to_string()));
    }

    if email.is_empty() || !email.contains('@') {
        return Err(AppError::BadRequest("Format email tidak valid".to_string()));
    }

    // Ensure email is not already registered in admins or athletes
    let existing_admin = sqlx::query("SELECT id FROM admins WHERE email = ?")
        .bind(&email)
        .fetch_optional(&state.db)
        .await?;

    let existing_athlete = sqlx::query("SELECT id FROM athletes WHERE email = ?")
        .bind(&email)
        .fetch_optional(&state.db)
        .await?;

    if existing_admin.is_some() || existing_athlete.is_some() {
        return Err(AppError::BadRequest(
            "Email sudah terdaftar. Silakan gunakan email lain atau login.".to_string(),
        ));
    }

    let password_hash = hash_password(&payload.password)?;
    let athlete_id = Uuid::new_v4().to_string();

    let message = if state.config.email_verification_enabled {
        let verification_token = Uuid::new_v4().to_string();

        sqlx::query(
            r#"
            INSERT INTO athletes (
                id, full_name, email, password_hash, is_verified, verification_token, is_active
            ) VALUES (?, ?, ?, ?, FALSE, ?, TRUE)
            "#,
        )
        .bind(&athlete_id)
        .bind(&full_name)
        .bind(&email)
        .bind(&password_hash)
        .bind(&verification_token)
        .execute(&state.db)
        .await?;

        let email_result = EmailService::send_verification_email(
            &state.config,
            &email,
            &full_name,
            &verification_token,
        )
        .await;

        match email_result {
            Ok(true) => format!(
                "Pendaftaran berhasil! Link verifikasi telah dikirim ke email {}. Silakan cek inbox/spam Anda sebelum login.",
                email
            ),
            Ok(false) => format!(
                "Pendaftaran berhasil! SMTP belum dikonfigurasi di .env — link verifikasi untuk {} telah dicetak di log terminal backend.",
                email
            ),
            Err(e) => {
                tracing::error!("Failed to send verification email to {}: {}", email, e);
                format!(
                    "Akun terdaftar di tabel athletes, namun pengiriman email gagal ({}). Periksa konfigurasi SMTP di .env.",
                    e
                )
            }
        }
    } else {
        // SMTP / Email verification disabled: mark athlete as verified immediately
        sqlx::query(
            r#"
            INSERT INTO athletes (
                id, full_name, email, password_hash, is_verified, verification_token, is_active
            ) VALUES (?, ?, ?, ?, TRUE, NULL, TRUE)
            "#,
        )
        .bind(&athlete_id)
        .bind(&full_name)
        .bind(&email)
        .bind(&password_hash)
        .execute(&state.db)
        .await?;

        "Pendaftaran berhasil! Akun Anda langsung aktif, silakan login menggunakan email dan password Anda.".to_string()
    };

    Ok((
        StatusCode::CREATED,
        Json(AuthResponse {
            success: true,
            message,
            user: None,
        }),
    ))
}

/// Verifies an athlete's email using the verification token sent to their inbox.
pub async fn verify_email(
    State(state): State<AppState>,
    Query(query): Query<VerifyEmailQuery>,
) -> Result<impl IntoResponse, AppError> {
    let token = query.token.trim();
    if token.is_empty() {
        return Err(AppError::BadRequest(
            "Token verifikasi tidak ditemukan.".to_string(),
        ));
    }

    let row = sqlx::query(
        "SELECT id, full_name, email, is_verified FROM athletes WHERE verification_token = ?",
    )
    .bind(token)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| {
        AppError::BadRequest("Link verifikasi tidak valid atau sudah kadaluarsa.".to_string())
    })?;

    let id: String = row.try_get("id")?;

    sqlx::query(
        "UPDATE athletes SET is_verified = TRUE, verification_token = NULL WHERE id = ?",
    )
    .bind(&id)
    .execute(&state.db)
    .await?;

    Ok(Json(VerifyEmailResponse {
        success: true,
        message: "Email berhasil diverifikasi! Sekarang Anda dapat login ke akun Anda.".to_string(),
    }))
}

/// Logs in either an Admin (from `admins`) or a verified Athlete (from `athletes`).
pub async fn login(
    State(state): State<AppState>,
    cookies: Cookies,
    Json(payload): Json<LoginRequest>,
) -> Result<impl IntoResponse, AppError> {
    let email = payload.email.trim().to_lowercase();

    // 1. Check admins table first
    if let Some(row) =
        sqlx::query("SELECT id, full_name, email, password_hash FROM admins WHERE email = ?")
            .bind(&email)
            .fetch_optional(&state.db)
            .await?
    {
        let id: String = row.try_get("id")?;
        let full_name: String = row.try_get("full_name")?;
        let password_hash: String = row.try_get("password_hash")?;

        let is_valid = verify_password(&payload.password, &password_hash)?;
        if !is_valid {
            return Err(AppError::Auth("Email atau password salah".to_string()));
        }

        let mut cookie = Cookie::new(SESSION_COOKIE_NAME, format!("admin:{}", id));
        cookie.set_http_only(true);
        cookie.set_path("/");
        cookies.add(cookie);

        return Ok(Json(AuthResponse {
            success: true,
            message: "Login berhasil".to_string(),
            user: Some(UserProfileResponse {
                id,
                full_name,
                email,
                role: "admin".to_string(),
            }),
        }));
    }

    // 2. Check athletes table
    if let Some(row) = sqlx::query(
        "SELECT id, full_name, email, password_hash, is_verified FROM athletes WHERE email = ?",
    )
    .bind(&email)
    .fetch_optional(&state.db)
    .await?
    {
        let id: String = row.try_get("id")?;
        let full_name: String = row.try_get("full_name")?;
        let password_hash: Option<String> = row.try_get("password_hash")?;
        let is_verified: bool = row.try_get("is_verified")?;

        let hash = password_hash.ok_or_else(|| {
            AppError::Auth(
                "Akun ini terdaftar melalui Strava OAuth dan tidak memiliki password lokal."
                    .to_string(),
            )
        })?;

        let is_valid = verify_password(&payload.password, &hash)?;
        if !is_valid {
            return Err(AppError::Auth("Email atau password salah".to_string()));
        }

        if state.config.email_verification_enabled && !is_verified {
            return Err(AppError::Unauthorized(
                "Email Anda belum diverifikasi. Silakan cek inbox email Anda dan klik link verifikasi terlebih dahulu.".to_string(),
            ));
        }

        let mut cookie = Cookie::new(SESSION_COOKIE_NAME, format!("athlete:{}", id));
        cookie.set_http_only(true);
        cookie.set_path("/");
        cookies.add(cookie);

        return Ok(Json(AuthResponse {
            success: true,
            message: "Login berhasil".to_string(),
            user: Some(UserProfileResponse {
                id,
                full_name,
                email,
                role: "athlete".to_string(),
            }),
        }));
    }

    Err(AppError::Auth("Email atau password salah".to_string()))
}

pub async fn logout(cookies: Cookies) -> impl IntoResponse {
    let mut cookie = Cookie::from(SESSION_COOKIE_NAME);
    cookie.set_path("/");
    cookies.remove(cookie);

    // Also clear legacy cookie name if present
    let mut legacy_cookie = Cookie::from("admin_session");
    legacy_cookie.set_path("/");
    cookies.remove(legacy_cookie);

    Json(serde_json::json!({
        "success": true,
        "message": "Logged out successfully"
    }))
}

pub async fn me(
    State(state): State<AppState>,
    cookies: Cookies,
) -> Result<impl IntoResponse, AppError> {
    let session = cookies
        .get(SESSION_COOKIE_NAME)
        .ok_or_else(|| AppError::Unauthorized("Not authenticated".to_string()))?;

    let raw = session.value();
    let (role, user_id) = raw
        .split_once(':')
        .ok_or_else(|| AppError::Unauthorized("Invalid session format".to_string()))?;

    if role == "admin" {
        let row = sqlx::query("SELECT id, full_name, email FROM admins WHERE id = ?")
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?
            .ok_or_else(|| AppError::Unauthorized("Session expired or invalid".to_string()))?;

        Ok(Json(UserProfileResponse {
            id: row.try_get("id")?,
            full_name: row.try_get("full_name")?,
            email: row.try_get("email")?,
            role: "admin".to_string(),
        }))
    } else if role == "athlete" {
        let row = sqlx::query("SELECT id, full_name, email FROM athletes WHERE id = ?")
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?
            .ok_or_else(|| AppError::Unauthorized("Session expired or invalid".to_string()))?;

        Ok(Json(UserProfileResponse {
            id: row.try_get("id")?,
            full_name: row.try_get("full_name")?,
            email: row.try_get::<Option<String>, _>("email")?.unwrap_or_default(),
            role: "athlete".to_string(),
        }))
    } else {
        Err(AppError::Unauthorized("Unknown role".to_string()))
    }
}
