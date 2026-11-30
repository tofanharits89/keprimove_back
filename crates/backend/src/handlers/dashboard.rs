use crate::{error::AppError, state::AppState};
use axum::{
    extract::{Query, State},
    http::{header, HeaderValue},
    response::IntoResponse,
    Json,
};
use chrono::{DateTime, NaiveDateTime, Utc};
use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder, Workbook};
use shared::{
    format_pace, ActivityListItem, DashboardFilterQuery, DashboardSummary, LeaderboardEntry,
};
use sqlx::{MySql, QueryBuilder, Row};

/// Resolves month filter:
/// - `Some("all")` => None (show all months)
/// - `Some("YYYY-MM")` => Some("YYYY-MM")
/// - `None` or empty => defaults to current month ("YYYY-MM")
fn resolve_month_filter(month: Option<&str>) -> Option<String> {
    match month.map(str::trim) {
        Some("all") => None,
        Some(m) if !m.is_empty() => Some(m.to_string()),
        _ => Some(Utc::now().format("%Y-%m").to_string()),
    }
}

/// Summary KPI cards (defaults to current month for distance & moving hours)
pub async fn get_summary(
    State(state): State<AppState>,
    Query(query): Query<DashboardFilterQuery>,
) -> Result<impl IntoResponse, AppError> {
    // 1. Total active athletes
    let row_athletes = sqlx::query("SELECT COUNT(*) as count FROM athletes WHERE is_active = TRUE")
        .fetch_one(&state.db)
        .await?;
    let total_active_athletes: i64 = row_athletes.try_get("count")?;

    // 2. Total validated activities, distance, and duration filtered by month / tag / sport
    let month_filter = resolve_month_filter(query.month.as_deref());
    let tag_filter = query
        .tag_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");
    let sport_filter = query
        .sport_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");

    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(
        r#"
        SELECT
            COUNT(*) as total_count,
            CAST(COALESCE(SUM(a.distance_meters), 0.0) AS DOUBLE) as total_distance_meters,
            CAST(COALESCE(SUM(a.moving_time_seconds), 0) AS SIGNED) as total_moving_seconds
        FROM activities a
        JOIN monitored_tags t ON a.matched_tag_id = t.id
        WHERE 1=1
        "#,
    );

    if let Some(m) = month_filter {
        qb.push(" AND DATE_FORMAT(a.start_date_local, '%Y-%m') = ");
        qb.push_bind(m);
    }
    if let Some(tag) = tag_filter {
        qb.push(" AND (a.matched_tag_id = ");
        qb.push_bind(tag);
        qb.push(" OR t.tag_name = ");
        qb.push_bind(tag);
        qb.push(")");
    }
    if let Some(sport) = sport_filter {
        qb.push(" AND LOWER(a.activity_type) = LOWER(");
        qb.push_bind(sport);
        qb.push(")");
    }

    let row_activities = qb.build().fetch_one(&state.db).await?;

    let total_validated_activities: i64 = row_activities.try_get("total_count")?;
    let total_distance_meters: f64 = row_activities.try_get("total_distance_meters")?;
    let total_moving_seconds: i64 = row_activities.try_get("total_moving_seconds")?;

    let total_distance_km = (total_distance_meters / 1000.0 * 10.0).round() / 10.0;
    let total_moving_hours = (total_moving_seconds as f64 / 3600.0 * 10.0).round() / 10.0;

    Ok(Json(DashboardSummary {
        total_active_athletes,
        total_validated_activities,
        total_distance_km,
        total_moving_hours,
    }))
}

/// Recent activities feed with monthly, tag, and sport filtering
pub async fn get_activities(
    State(state): State<AppState>,
    Query(query): Query<DashboardFilterQuery>,
) -> Result<impl IntoResponse, AppError> {
    let month_filter = resolve_month_filter(query.month.as_deref());
    let tag_filter = query
        .tag_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");
    let sport_filter = query
        .sport_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");

    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(
        r#"
        SELECT
            a.id, a.strava_activity_id, a.name, a.description, a.activity_type,
            a.distance_meters, a.moving_time_seconds, a.total_elevation_gain,
            a.start_date_local,
            ath.full_name as athlete_name,
            ath.profile_picture_url as athlete_picture,
            t.tag_name as matched_tag_name
        FROM activities a
        JOIN athletes ath ON a.athlete_id = ath.id
        JOIN monitored_tags t ON a.matched_tag_id = t.id
        WHERE 1=1
        "#,
    );

    if let Some(m) = month_filter {
        qb.push(" AND DATE_FORMAT(a.start_date_local, '%Y-%m') = ");
        qb.push_bind(m);
    }
    if let Some(tag) = tag_filter {
        qb.push(" AND (a.matched_tag_id = ");
        qb.push_bind(tag);
        qb.push(" OR t.tag_name = ");
        qb.push_bind(tag);
        qb.push(")");
    }
    if let Some(sport) = sport_filter {
        qb.push(" AND LOWER(a.activity_type) = LOWER(");
        qb.push_bind(sport);
        qb.push(")");
    }

    qb.push(" ORDER BY a.start_date_local DESC LIMIT 100");

    let rows = qb.build().fetch_all(&state.db).await?;

    let mut list = Vec::new();
    for row in rows {
        let distance_meters: f64 = row.try_get("distance_meters")?;
        let moving_time_seconds: i32 = row.try_get("moving_time_seconds")?;
        let distance_km = (distance_meters / 1000.0 * 100.0).round() / 100.0;
        let pace_formatted = format_pace(distance_meters, moving_time_seconds);

        list.push(ActivityListItem {
            id: row.try_get("id")?,
            strava_activity_id: row.try_get("strava_activity_id")?,
            athlete_name: row.try_get("athlete_name")?,
            athlete_picture: row.try_get("athlete_picture")?,
            matched_tag_name: row.try_get("matched_tag_name")?,
            name: row.try_get("name")?,
            description: row.try_get("description")?,
            activity_type: row.try_get("activity_type")?,
            distance_km,
            moving_time_seconds,
            pace_formatted,
            total_elevation_gain: row.try_get("total_elevation_gain")?,
            start_date_local: DateTime::<Utc>::from_naive_utc_and_offset(
                row.try_get("start_date_local")?,
                Utc,
            ),
        });
    }

    Ok(Json(list))
}

/// Full Leaderboard of ALL active participants per month
pub async fn get_leaderboard(
    State(state): State<AppState>,
    Query(query): Query<DashboardFilterQuery>,
) -> Result<impl IntoResponse, AppError> {
    let month_filter = resolve_month_filter(query.month.as_deref());
    let tag_filter = query
        .tag_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");
    let sport_filter = query
        .sport_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");

    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(
        r#"
        SELECT
            ath.id as athlete_id,
            ath.full_name as athlete_name,
            ath.profile_picture_url,
            COUNT(a.id) as activity_count,
            CAST(COALESCE(SUM(a.distance_meters), 0.0) AS DOUBLE) as total_distance_meters,
            CAST(COALESCE(SUM(a.moving_time_seconds), 0) AS SIGNED) as total_moving_seconds
        FROM athletes ath
        LEFT JOIN activities a ON ath.id = a.athlete_id
        "#,
    );

    if let Some(m) = month_filter {
        qb.push(" AND DATE_FORMAT(a.start_date_local, '%Y-%m') = ");
        qb.push_bind(m);
    }
    if let Some(sport) = sport_filter {
        qb.push(" AND LOWER(a.activity_type) = LOWER(");
        qb.push_bind(sport);
        qb.push(")");
    }
    if let Some(tag) = tag_filter {
        qb.push(
            " AND a.matched_tag_id IN (SELECT id FROM monitored_tags WHERE id = ",
        );
        qb.push_bind(tag);
        qb.push(" OR tag_name = ");
        qb.push_bind(tag);
        qb.push(")");
    }

    qb.push(
        r#"
        WHERE ath.is_active = TRUE
        GROUP BY ath.id, ath.full_name, ath.profile_picture_url
        ORDER BY total_distance_meters DESC, activity_count DESC, ath.full_name ASC
        "#,
    );

    let rows = qb.build().fetch_all(&state.db).await?;

    let mut leaderboard = Vec::new();
    for (idx, row) in rows.into_iter().enumerate() {
        let dist_m: f64 = row.try_get("total_distance_meters")?;
        let mov_s: i64 = row.try_get("total_moving_seconds")?;

        leaderboard.push(LeaderboardEntry {
            rank: idx + 1,
            athlete_id: row.try_get("athlete_id")?,
            athlete_name: row.try_get("athlete_name")?,
            profile_picture_url: row.try_get("profile_picture_url")?,
            total_distance_km: (dist_m / 1000.0 * 10.0).round() / 10.0,
            activity_count: row.try_get("activity_count")?,
            total_moving_hours: (mov_s as f64 / 3600.0 * 10.0).round() / 10.0,
        });
    }

    Ok(Json(leaderboard))
}

fn format_duration_hms(total_seconds: i32) -> String {
    let secs = total_seconds.max(0);
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{:02}:{:02}:{:02}", h, m, s)
}

fn sanitize_filename_part(input: &str) -> String {
    let cleaned: String = input
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if cleaned.is_empty() {
        "semua".to_string()
    } else {
        cleaned
    }
}

/// Export Leaderboard to Excel (.xlsx) filtered by month, tag, and sport
pub async fn export_leaderboard_excel(
    State(state): State<AppState>,
    Query(query): Query<DashboardFilterQuery>,
) -> Result<impl IntoResponse, AppError> {
    let month_filter = resolve_month_filter(query.month.as_deref());
    let period_label = month_filter
        .clone()
        .unwrap_or_else(|| "semua_bulan".to_string());
    let tag_filter = query
        .tag_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");
    let sport_filter = query
        .sport_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");

    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(
        r#"
        SELECT
            ath.full_name as athlete_name,
            COUNT(a.id) as activity_count,
            CAST(COALESCE(SUM(a.distance_meters), 0.0) AS DOUBLE) as total_distance_meters,
            CAST(COALESCE(SUM(a.moving_time_seconds), 0) AS SIGNED) as total_moving_seconds
        FROM athletes ath
        LEFT JOIN activities a ON ath.id = a.athlete_id
        "#,
    );

    if let Some(m) = &month_filter {
        qb.push(" AND DATE_FORMAT(a.start_date_local, '%Y-%m') = ");
        qb.push_bind(m.clone());
    }
    if let Some(sport) = sport_filter {
        qb.push(" AND LOWER(a.activity_type) = LOWER(");
        qb.push_bind(sport);
        qb.push(")");
    }
    if let Some(tag) = tag_filter {
        qb.push(" AND a.matched_tag_id IN (SELECT id FROM monitored_tags WHERE id = ");
        qb.push_bind(tag);
        qb.push(" OR tag_name = ");
        qb.push_bind(tag);
        qb.push(")");
    }

    qb.push(
        r#"
        WHERE ath.is_active = TRUE
        GROUP BY ath.id, ath.full_name
        ORDER BY total_distance_meters DESC, activity_count DESC, ath.full_name ASC
        "#,
    );

    let rows = qb.build().fetch_all(&state.db).await?;

    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    worksheet
        .set_name("Leaderboard")
        .map_err(|e| AppError::Internal(e.to_string()))?;

    let header_format = Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x0A3656))
        .set_align(FormatAlign::Center)
        .set_border(FormatBorder::Thin);

    let text_format = Format::new().set_border(FormatBorder::Thin);
    let center_format = Format::new()
        .set_align(FormatAlign::Center)
        .set_border(FormatBorder::Thin);
    let km_format = Format::new()
        .set_num_format("0.00")
        .set_align(FormatAlign::Right)
        .set_border(FormatBorder::Thin);
    let hours_format = Format::new()
        .set_num_format("0.0")
        .set_align(FormatAlign::Right)
        .set_border(FormatBorder::Thin);

    let headers = [
        "Peringkat",
        "Nama Peserta",
        "Total Jarak (km)",
        "Jumlah Sesi Valid",
        "Total Waktu Bergerak (Jam)",
    ];
    for (col, title) in headers.iter().enumerate() {
        worksheet
            .write_string_with_format(0, col as u16, *title, &header_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
    }

    for (idx, row) in rows.into_iter().enumerate() {
        let excel_row = (idx + 1) as u32;
        let athlete_name: String = row.try_get("athlete_name")?;
        let activity_count: i64 = row.try_get("activity_count")?;
        let dist_m: f64 = row.try_get("total_distance_meters")?;
        let mov_s: i64 = row.try_get("total_moving_seconds")?;

        let distance_km = (dist_m / 1000.0 * 100.0).round() / 100.0;
        let moving_hours = (mov_s as f64 / 3600.0 * 10.0).round() / 10.0;

        worksheet
            .write_number_with_format(excel_row, 0, (idx + 1) as f64, &center_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_string_with_format(excel_row, 1, &athlete_name, &text_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_number_with_format(excel_row, 2, distance_km, &km_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_number_with_format(excel_row, 3, activity_count as f64, &center_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_number_with_format(excel_row, 4, moving_hours, &hours_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
    }

    worksheet
        .set_column_width(0, 12)
        .map_err(|e| AppError::Internal(e.to_string()))?;
    worksheet
        .set_column_width(1, 30)
        .map_err(|e| AppError::Internal(e.to_string()))?;
    worksheet
        .set_column_width(2, 18)
        .map_err(|e| AppError::Internal(e.to_string()))?;
    worksheet
        .set_column_width(3, 18)
        .map_err(|e| AppError::Internal(e.to_string()))?;
    worksheet
        .set_column_width(4, 26)
        .map_err(|e| AppError::Internal(e.to_string()))?;

    let buffer = workbook
        .save_to_buffer()
        .map_err(|e| AppError::Internal(e.to_string()))?;

    let filename = format!(
        "leaderboard_keprimove_{}.xlsx",
        sanitize_filename_part(&period_label)
    );
    let disposition = format!("attachment; filename=\"{}\"", filename);

    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static(
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                ),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&disposition)
                    .map_err(|e| AppError::Internal(e.to_string()))?,
            ),
        ],
        buffer,
    ))
}

/// Export Activities Dashboard to Excel (.xlsx) filtered by month, tag, and sport
pub async fn export_activities_excel(
    State(state): State<AppState>,
    Query(query): Query<DashboardFilterQuery>,
) -> Result<impl IntoResponse, AppError> {
    let month_filter = resolve_month_filter(query.month.as_deref());
    let period_label = month_filter
        .clone()
        .unwrap_or_else(|| "semua_bulan".to_string());
    let tag_filter = query
        .tag_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");
    let sport_filter = query
        .sport_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");

    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(
        r#"
        SELECT
            a.strava_activity_id, a.name, a.activity_type,
            a.distance_meters, a.moving_time_seconds, a.total_elevation_gain,
            a.start_date_local,
            ath.full_name as athlete_name,
            t.tag_name as matched_tag_name
        FROM activities a
        JOIN athletes ath ON a.athlete_id = ath.id
        JOIN monitored_tags t ON a.matched_tag_id = t.id
        WHERE 1=1
        "#,
    );

    if let Some(m) = &month_filter {
        qb.push(" AND DATE_FORMAT(a.start_date_local, '%Y-%m') = ");
        qb.push_bind(m.clone());
    }
    if let Some(tag) = tag_filter {
        qb.push(" AND (a.matched_tag_id = ");
        qb.push_bind(tag);
        qb.push(" OR t.tag_name = ");
        qb.push_bind(tag);
        qb.push(")");
    }
    if let Some(sport) = sport_filter {
        qb.push(" AND LOWER(a.activity_type) = LOWER(");
        qb.push_bind(sport);
        qb.push(")");
    }

    qb.push(" ORDER BY a.start_date_local DESC");

    let rows = qb.build().fetch_all(&state.db).await?;

    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    worksheet
        .set_name("Aktivitas")
        .map_err(|e| AppError::Internal(e.to_string()))?;

    let header_format = Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x0A3656))
        .set_align(FormatAlign::Center)
        .set_border(FormatBorder::Thin);

    let text_format = Format::new().set_border(FormatBorder::Thin);
    let center_format = Format::new()
        .set_align(FormatAlign::Center)
        .set_border(FormatBorder::Thin);
    let km_format = Format::new()
        .set_num_format("0.00")
        .set_align(FormatAlign::Right)
        .set_border(FormatBorder::Thin);
    let elev_format = Format::new()
        .set_num_format("0.0")
        .set_align(FormatAlign::Right)
        .set_border(FormatBorder::Thin);

    let headers = [
        "No",
        "Nama Peserta",
        "Jarak (km)",
        "Judul Aktivitas",
        "Jenis Olahraga",
        "Tagar",
        "Pace",
        "Durasi",
        "Elevasi (m)",
        "Tanggal & Waktu",
        "Link Strava (Validasi)",
    ];
    for (col, title) in headers.iter().enumerate() {
        worksheet
            .write_string_with_format(0, col as u16, *title, &header_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
    }

    for (idx, row) in rows.into_iter().enumerate() {
        let excel_row = (idx + 1) as u32;
        let strava_activity_id: i64 = row.try_get("strava_activity_id")?;
        let athlete_name: String = row.try_get("athlete_name")?;
        let name: String = row.try_get("name")?;
        let activity_type: String = row.try_get("activity_type")?;
        let matched_tag_name: String = row.try_get("matched_tag_name")?;
        let distance_meters: f64 = row.try_get("distance_meters")?;
        let moving_time_seconds: i32 = row.try_get("moving_time_seconds")?;
        let total_elevation_gain: f64 = row.try_get("total_elevation_gain")?;
        let start_date_naive: NaiveDateTime = row.try_get("start_date_local")?;

        let distance_km = (distance_meters / 1000.0 * 100.0).round() / 100.0;
        let pace_formatted = format_pace(distance_meters, moving_time_seconds);
        let duration_str = format_duration_hms(moving_time_seconds);
        let date_str = start_date_naive.format("%Y-%m-%d %H:%M").to_string();
        let strava_url = format!("https://www.strava.com/activities/{}", strava_activity_id);

        worksheet
            .write_number_with_format(excel_row, 0, (idx + 1) as f64, &center_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_string_with_format(excel_row, 1, &athlete_name, &text_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_number_with_format(excel_row, 2, distance_km, &km_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_string_with_format(excel_row, 3, &name, &text_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_string_with_format(excel_row, 4, &activity_type, &center_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_string_with_format(excel_row, 5, &matched_tag_name, &center_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_string_with_format(excel_row, 6, &pace_formatted, &center_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_string_with_format(excel_row, 7, &duration_str, &center_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_number_with_format(excel_row, 8, total_elevation_gain, &elev_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_string_with_format(excel_row, 9, &date_str, &center_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        worksheet
            .write_string_with_format(excel_row, 10, &strava_url, &text_format)
            .map_err(|e| AppError::Internal(e.to_string()))?;
    }

    let widths = [6.0, 26.0, 14.0, 32.0, 16.0, 18.0, 14.0, 12.0, 14.0, 18.0, 42.0];
    for (col, w) in widths.iter().enumerate() {
        worksheet
            .set_column_width(col as u16, *w)
            .map_err(|e| AppError::Internal(e.to_string()))?;
    }

    let buffer = workbook
        .save_to_buffer()
        .map_err(|e| AppError::Internal(e.to_string()))?;

    let filename = format!(
        "aktivitas_keprimove_{}.xlsx",
        sanitize_filename_part(&period_label)
    );
    let disposition = format!("attachment; filename=\"{}\"", filename);

    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static(
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                ),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&disposition)
                    .map_err(|e| AppError::Internal(e.to_string()))?,
            ),
        ],
        buffer,
    ))
}
