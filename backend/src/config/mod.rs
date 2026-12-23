use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;

use axum::http::Uri;
use secrecy::{ExposeSecret, SecretString};

#[derive(Debug)]
pub struct Config {
    pub bind_addr: SocketAddr,
    pub database_url: SecretString,
    pub log_level: String,
    pub static_dir: PathBuf,
    pub cors_allowed_origins: Vec<String>,
    pub encryption_key_file: Option<PathBuf>,
    pub encryption_key_version: String,
    pub session_ttl_hours: i64,
    pub cookie_secure: bool,
    pub graph_tenant_id: Option<String>,
    pub graph_client_id: Option<String>,
    pub graph_authority: String,
    pub timezone: String,
}

pub fn validate_timezone(input: &str) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '_' | '-' | '+'))
    {
        return Err("invalid TZ".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn resolved_timezone() -> Result<String, String> {
    if let Ok(value) = env::var("TZ")
        && !value.trim().is_empty()
    {
        return validate_timezone(&value);
    }
    Ok("UTC".to_string())
}

pub fn parse_addr(input: &str) -> Result<SocketAddr, String> {
    input
        .parse::<SocketAddr>()
        .map_err(|_| "invalid LISTBRIDGE_HTTP_ADDR".to_string())
}

pub fn validate_graph_authority(input: &str) -> Result<String, String> {
    let normalized = input.trim().trim_end_matches('/').to_string();
    if normalized.is_empty()
        || (!normalized.starts_with("https://") && !normalized.starts_with("http://localhost"))
    {
        return Err(
            "LISTBRIDGE_GRAPH_AUTHORITY must be https://... (or localhost for tests)".to_string(),
        );
    }
    Ok(normalized)
}

pub fn validate_origin(input: &str) -> Result<(), String> {
    let uri = input
        .parse::<Uri>()
        .map_err(|_| "invalid CORS origin".to_string())?;
    if !matches!(uri.scheme_str(), Some("http" | "https")) {
        return Err("CORS origin must use http or https".to_string());
    }
    let authority = uri
        .authority()
        .ok_or_else(|| "CORS origin must include a host".to_string())?;
    if authority.as_str().contains('@') {
        return Err("CORS origin must not include userinfo".to_string());
    }
    if uri.path() != "/" || uri.query().is_some() {
        return Err("CORS origin must not include a path or query".to_string());
    }

    Ok(())
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let database_url = if let Ok(path) = env::var("DATABASE_URL_FILE") {
            crate::security::read_secret_file(path)
                .map_err(|_| "DATABASE_URL_FILE is invalid".to_string())?
        } else {
            SecretString::from(
                env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is required".to_string())?,
            )
        };
        if database_url.expose_secret().trim().is_empty() {
            return Err("DATABASE_URL is required".to_string());
        }
        if !database_url.expose_secret().starts_with("postgres://")
            && !database_url.expose_secret().starts_with("postgresql://")
        {
            return Err("DATABASE_URL must be a PostgreSQL URL".to_string());
        }

        let bind_addr = parse_addr(
            &env::var("LISTBRIDGE_HTTP_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string()),
        )?;
        let log_level = env::var("LISTBRIDGE_LOG_LEVEL").unwrap_or_else(|_| "info".to_string());
        let static_dir = PathBuf::from(
            env::var("LISTBRIDGE_STATIC_DIR").unwrap_or_else(|_| "frontend/dist".to_string()),
        );
        let cors_allowed_origins: Vec<String> = env::var("LISTBRIDGE_CORS_ALLOWED_ORIGINS")
            .unwrap_or_else(|_| "http://localhost:5173".to_string())
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect();
        for origin in cors_allowed_origins.iter().map(String::as_str) {
            validate_origin(origin)?;
        }
        let encryption_key_file = env::var("LISTBRIDGE_ENCRYPTION_KEY_FILE")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from);
        let encryption_key_version = env::var("LISTBRIDGE_ENCRYPTION_KEY_VERSION")
            .unwrap_or_else(|_| "v1".to_string())
            .trim()
            .to_string();
        if encryption_key_version.is_empty() {
            return Err("LISTBRIDGE_ENCRYPTION_KEY_VERSION cannot be empty".to_string());
        }
        let session_ttl_hours = env::var("LISTBRIDGE_SESSION_TTL_HOURS")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(12);
        let cookie_secure = env::var("LISTBRIDGE_COOKIE_SECURE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        let graph_tenant_id = env::var("LISTBRIDGE_GRAPH_TENANT_ID")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let graph_client_id = env::var("LISTBRIDGE_GRAPH_CLIENT_ID")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let graph_authority = validate_graph_authority(
            &env::var("LISTBRIDGE_GRAPH_AUTHORITY")
                .unwrap_or_else(|_| "https://login.microsoftonline.com".to_string()),
        )?;
        let timezone = resolved_timezone()?;

        Ok(Self {
            bind_addr,
            database_url,
            log_level,
            static_dir,
            cors_allowed_origins,
            encryption_key_file,
            encryption_key_version,
            session_ttl_hours,
            cookie_secure,
            graph_tenant_id,
            graph_client_id,
            graph_authority,
            timezone,
        })
    }

    #[cfg(test)]
    fn from_values(
        bind_addr: SocketAddr,
        database_url: SecretString,
        encryption_key_version: String,
    ) -> Self {
        Self {
            bind_addr,
            database_url,
            log_level: "info".to_string(),
            static_dir: PathBuf::from("frontend/dist"),
            cors_allowed_origins: Vec::new(),
            encryption_key_file: None,
            encryption_key_version,
            session_ttl_hours: 12,
            cookie_secure: false,
            graph_tenant_id: None,
            graph_client_id: None,
            graph_authority: "https://login.microsoftonline.com".to_string(),
            timezone: "UTC".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Config;
    use super::parse_addr;
    use super::validate_graph_authority;
    use super::validate_origin;
    use super::validate_timezone;
    use secrecy::SecretString;
    use std::net::SocketAddr;

    #[test]
    fn parses_valid_address() {
        let addr = parse_addr("127.0.0.1:8080").expect("valid address");
        assert_eq!(addr.port(), 8080);
    }

    #[test]
    fn rejects_invalid_address() {
        assert!(parse_addr("not-an-address").is_err());
    }

    #[test]
    fn accepts_valid_cors_origin() {
        assert!(validate_origin("http://localhost:8080").is_ok());
        assert!(validate_origin("https://app.example.test").is_ok());
    }

    #[test]
    fn rejects_cors_origin_with_path_or_query() {
        assert!(validate_origin("https://app.example.test/callback").is_err());
        assert!(validate_origin("https://app.example.test?x=1").is_err());
    }

    #[test]
    fn graph_authority_requires_https_except_localhost() {
        assert_eq!(
            validate_graph_authority("https://login.microsoftonline.us/").expect("valid authority"),
            "https://login.microsoftonline.us"
        );
        assert!(validate_graph_authority("http://evil.example.test").is_err());
        assert!(validate_graph_authority("").is_err());
    }

    #[test]
    fn validates_timezone_names() {
        assert_eq!(
            validate_timezone(" Asia/Jakarta ").expect("valid timezone"),
            "Asia/Jakarta"
        );
        assert_eq!(validate_timezone("UTC").expect("valid timezone"), "UTC");
        assert!(validate_timezone("").is_err());
        assert!(validate_timezone("Asia/Jakarta'; DROP TABLE x; --").is_err());
    }

    #[test]
    fn debug_output_redacts_database_url() {
        let addr = "127.0.0.1:8080"
            .parse::<SocketAddr>()
            .expect("valid address");
        let config = Config::from_values(
            addr,
            SecretString::from("postgres://user:super-secret-value@db:5432/app".to_string()),
            "v1".to_string(),
        );
        let rendered = format!("{config:?}");
        assert!(!rendered.contains("super-secret-value"));
        assert!(!rendered.contains("postgres://"));
    }
}
