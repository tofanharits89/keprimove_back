use std::env;

#[derive(Clone, Debug)]
pub struct Config {
    pub database_url: String,
    pub strava_client_id: String,
    pub strava_client_secret: String,
    pub strava_redirect_uri: String,
    pub strava_webhook_verify_token: String,
    pub server_port: u16,
    #[allow(dead_code)]
    pub session_secret: String,
    pub frontend_url: String,
    pub email_verification_enabled: bool,
    pub smtp_host: Option<String>,
    pub smtp_port: u16,
    pub smtp_username: Option<String>,
    pub smtp_password: Option<String>,
    pub smtp_from: String,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        dotenvy::dotenv().ok();

        let database_url = env::var("DATABASE_URL")
            .unwrap_or_else(|_| "mysql://root:Sintesa1234!@10.16.2.217:3306/db_kepri_new".to_string());

        let strava_client_id = env::var("STRAVA_CLIENT_ID")
            .map_err(|_| "STRAVA_CLIENT_ID must be set in environment".to_string())?;

        let strava_client_secret = env::var("STRAVA_CLIENT_SECRET")
            .map_err(|_| "STRAVA_CLIENT_SECRET must be set in environment".to_string())?;

        let strava_redirect_uri = env::var("STRAVA_REDIRECT_URI")
            .unwrap_or_else(|_| "http://localhost:3007/api/auth/strava/callback".to_string());

        let strava_webhook_verify_token = env::var("STRAVA_WEBHOOK_VERIFY_TOKEN")
            .unwrap_or_else(|_| "custom_random_verify_token".to_string());

        let server_port = env::var("SERVER_PORT")
            .ok()
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(3007);

        let session_secret = env::var("SESSION_SECRET")
            .unwrap_or_else(|_| "default_session_secret_key_minimum_32_characters_12345".to_string());

        let frontend_url = env::var("FRONTEND_URL")
            .unwrap_or_else(|_| "http://localhost:3008".to_string());

        let email_verification_enabled = env::var("EMAIL_VERIFICATION_ENABLED")
            .map(|v| matches!(v.trim().to_lowercase().as_str(), "true" | "1" | "yes"))
            .unwrap_or(false);

        let smtp_host = env::var("SMTP_HOST").ok().filter(|s| !s.trim().is_empty());
        let smtp_port = env::var("SMTP_PORT")
            .ok()
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(587);
        let smtp_username = env::var("SMTP_USERNAME").ok().filter(|s| !s.trim().is_empty());
        let smtp_password = env::var("SMTP_PASSWORD").ok().filter(|s| !s.trim().is_empty());
        let smtp_from = env::var("SMTP_FROM")
            .unwrap_or_else(|_| "KepriMove <no-reply@keprimove.com>".to_string());

        Ok(Self {
            database_url,
            strava_client_id,
            strava_client_secret,
            strava_redirect_uri,
            strava_webhook_verify_token,
            server_port,
            session_secret,
            frontend_url,
            email_verification_enabled,
            smtp_host,
            smtp_port,
            smtp_username,
            smtp_password,
            smtp_from,
        })
    }
}
