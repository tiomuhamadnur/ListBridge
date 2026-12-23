use axum::{Json, Router, routing::get};
use serde_json::{Value, json};

use crate::auth::AppState;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/version", get(version))
}

fn current_version() -> String {
    std::env::var("LISTBRIDGE_VERSION")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

fn parse_version(value: &str) -> Option<Vec<u64>> {
    let trimmed = value.trim().trim_start_matches('v');
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
    let parts: Vec<u64> = core
        .split('.')
        .map(str::parse::<u64>)
        .collect::<Result<_, _>>()
        .ok()?;
    if parts.is_empty() { None } else { Some(parts) }
}

fn is_newer(latest: &str, current: &str) -> bool {
    let Some(latest) = parse_version(latest) else {
        return false;
    };
    let Some(current) = parse_version(current) else {
        return false;
    };
    let length = latest.len().max(current.len());
    for index in 0..length {
        let left = latest.get(index).copied().unwrap_or(0);
        let right = current.get(index).copied().unwrap_or(0);
        if left != right {
            return left > right;
        }
    }
    false
}

async fn version() -> Json<Value> {
    let current = current_version();
    let latest = std::env::var("LISTBRIDGE_LATEST_VERSION")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let update_available = latest
        .as_deref()
        .map(|latest| is_newer(latest, &current))
        .unwrap_or(false);
    let release_url = std::env::var("LISTBRIDGE_RELEASE_URL")
        .ok()
        .filter(|value| value.starts_with("https://"));
    Json(json!({
        "current_version": current,
        "latest_version": latest,
        "update_available": update_available,
        "release_url": release_url,
        "auto_update": false,
        "update_instructions": "Update manually: pull the new image tag, run migrations, then restart the stack. Automatic updates are disabled.",
    }))
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn compares_numeric_versions() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v1.0.1", "1.0.0"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("0.9.9", "1.0.0"));
        assert!(!is_newer("not-a-version", "1.0.0"));
    }
}
