mod config;
mod db;
mod error;
mod handlers;
mod services;
mod state;

use anyhow::Result;
use axum::{
    routing::{get, patch, post},
    Router,
};
use config::Config;
use db::init_db;
use handlers::{
    athletes::{list_athletes, sync_all_athletes, sync_athlete},
    auth::{login, logout, me, register, verify_email},
    dashboard::{
        export_activities_excel, export_leaderboard_excel, get_activities, get_leaderboard,
        get_summary,
    },
    strava_auth::{connect_strava, strava_callback},
    tags::{create_tag, list_tags, toggle_tag},
    webhook::{handle_event, verify_webhook},
};
use state::AppState;
use std::net::SocketAddr;
use tower_cookies::CookieManagerLayer;
use tower_http::{
    cors::{Any, CorsLayer},
    trace::TraceLayer,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<()> {
    // 1. Initialize Tracing Subscriber
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "backend=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    // 2. Load Configuration
    let config = Config::from_env().map_err(|e| anyhow::anyhow!(e))?;
    let server_port = config.server_port;

    tracing::info!("Initializing MySQL Database Pool...");
    let db = init_db(&config.database_url).await?;

    let app_state = AppState::new(db, config);

    // 3. Build API Router
    let app = Router::new()
        // Auth Endpoints
        .route("/api/auth/register", post(register))
        .route("/api/auth/verify-email", get(verify_email))
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/me", get(me))
        // Strava OAuth Endpoints
        .route("/api/auth/strava/connect", get(connect_strava))
        .route("/api/auth/strava/callback", get(strava_callback))
        // Strava Webhook Endpoints
        .route(
            "/api/webhooks/strava",
            get(verify_webhook).post(handle_event),
        )
        // Dashboard & Analytics Endpoints
        .route("/api/dashboard/summary", get(get_summary))
        .route("/api/dashboard/activities", get(get_activities))
        .route("/api/dashboard/activities/export", get(export_activities_excel))
        .route("/api/dashboard/leaderboard", get(get_leaderboard))
        .route("/api/dashboard/leaderboard/export", get(export_leaderboard_excel))
        // Tags Management Endpoints
        .route("/api/tags", get(list_tags).post(create_tag))
        .route("/api/tags/:id/toggle", patch(toggle_tag))
        // Athletes Management Endpoints
        .route("/api/athletes", get(list_athletes))
        .route("/api/athletes/sync-all", post(sync_all_athletes))
        .route("/api/athletes/:id/sync", post(sync_athlete))
        // Middleware Layers
        .layer(CookieManagerLayer::new())
        .layer(TraceLayer::new_for_http())
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any),
        )
        .with_state(app_state);

    // 4. Start Server Listener
    let addr = SocketAddr::from(([0, 0, 0, 0], server_port));
    tracing::info!("Server listening on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
