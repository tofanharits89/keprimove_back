-- Migration: Initial Schema for Strava Activity Monitoring (MySQL)
-- Tables: admins, monitored_tags, athletes, activities

CREATE TABLE IF NOT EXISTS admins (
    id CHAR(36) NOT NULL PRIMARY KEY,
    full_name VARCHAR(150) NOT NULL,
    email VARCHAR(255) NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS monitored_tags (
    id CHAR(36) NOT NULL PRIMARY KEY,
    tag_name VARCHAR(100) NOT NULL UNIQUE,
    description TEXT,
    start_date DATETIME NULL,
    end_date DATETIME NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS athletes (
    id CHAR(36) NOT NULL PRIMARY KEY,
    strava_athlete_id BIGINT NOT NULL UNIQUE,
    full_name VARCHAR(150) NOT NULL,
    profile_picture_url TEXT NULL,
    access_token TEXT NOT NULL,
    refresh_token TEXT NOT NULL,
    token_expires_at DATETIME NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS activities (
    id CHAR(36) NOT NULL PRIMARY KEY,
    strava_activity_id BIGINT NOT NULL UNIQUE,
    athlete_id CHAR(36) NOT NULL,
    matched_tag_id CHAR(36) NOT NULL,
    name TEXT NOT NULL,
    description TEXT NULL,
    activity_type VARCHAR(50) NOT NULL,
    distance_meters DOUBLE NOT NULL,
    moving_time_seconds INT NOT NULL,
    elapsed_time_seconds INT NOT NULL,
    total_elevation_gain DOUBLE NOT NULL DEFAULT 0.0,
    start_date_local DATETIME NOT NULL,
    synced_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT fk_activities_athlete FOREIGN KEY (athlete_id) REFERENCES athletes(id) ON DELETE CASCADE,
    CONSTRAINT fk_activities_tag FOREIGN KEY (matched_tag_id) REFERENCES monitored_tags(id) ON DELETE RESTRICT,
    INDEX idx_activities_athlete (athlete_id),
    INDEX idx_activities_matched_tag (matched_tag_id),
    INDEX idx_activities_start_date (start_date_local)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
