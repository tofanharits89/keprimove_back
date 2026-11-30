-- Migration: Support Athlete Email/Password Registration & Email Verification
-- Make Strava OAuth columns nullable so athletes can register first and connect Strava later

ALTER TABLE athletes
    MODIFY COLUMN strava_athlete_id BIGINT NULL,
    MODIFY COLUMN access_token TEXT NULL,
    MODIFY COLUMN refresh_token TEXT NULL,
    MODIFY COLUMN token_expires_at DATETIME NULL,
    ADD COLUMN email VARCHAR(255) NULL UNIQUE AFTER full_name,
    ADD COLUMN password_hash TEXT NULL AFTER email,
    ADD COLUMN is_verified BOOLEAN NOT NULL DEFAULT FALSE AFTER password_hash,
    ADD COLUMN verification_token VARCHAR(255) NULL AFTER is_verified,
    ADD INDEX idx_athletes_verification_token (verification_token);
