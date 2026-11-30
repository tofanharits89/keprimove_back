/// Checks if the given text contains the specified tag (case-insensitive).
pub fn contains_tag(text: &str, tag_name: &str) -> bool {
    let lower_text = text.to_lowercase();
    let lower_tag = normalize_tag(tag_name);

    // Also check without the leading '#' in case the user omitted or included it
    let tag_raw = lower_tag.trim_start_matches('#');

    lower_text.contains(&lower_tag) || lower_text.contains(&format!("#{}", tag_raw))
}

/// Normalizes tag to lowercase and ensures it starts with `#`
pub fn normalize_tag(tag: &str) -> String {
    let trimmed = tag.trim().to_lowercase();
    if trimmed.starts_with('#') {
        trimmed
    } else {
        format!("#{}", trimmed)
    }
}

/// Formats distance in meters and time in seconds into running pace "MM:SS /km"
pub fn format_pace(distance_meters: f64, moving_time_seconds: i32) -> String {
    if distance_meters <= 0.0 || moving_time_seconds <= 0 {
        return "-".to_string();
    }

    let distance_km = distance_meters / 1000.0;
    let seconds_per_km = (moving_time_seconds as f64) / distance_km;

    let minutes = (seconds_per_km / 60.0).floor() as i32;
    let remaining_seconds = (seconds_per_km % 60.0).round() as i32;

    format!("{}:{:02} /km", minutes, remaining_seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_contains_tag() {
        assert!(contains_tag("Morning run with #LariPagi2026", "#laripagi2026"));
        assert!(contains_tag("Morning run with #LARIPAGI2026", "laripagi2026"));
        assert!(!contains_tag("Just a normal run", "#laripagi2026"));
    }

    #[test]
    fn test_normalize_tag() {
        assert_eq!(normalize_tag("LariPagi"), "#laripagi");
        assert_eq!(normalize_tag("#GowesSehat"), "#gowessehat");
    }

    #[test]
    fn test_format_pace() {
        // 5 km in 1500 seconds (25 minutes) -> 5:00 /km
        assert_eq!(format_pace(5000.0, 1500), "5:00 /km");
    }
}
