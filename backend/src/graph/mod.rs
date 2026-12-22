pub mod client;
pub mod ropc;

pub use client::GraphClient;
pub use ropc::{RopcAuthProvider, RopcConfig};

pub const DEFAULT_GRAPH_BASE: &str = "https://graph.microsoft.com/v1.0";

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthErrorKind {
    InvalidCredentials,
    MfaRequired,
    ConditionalAccessBlocked,
    ConsentRequired,
    PermissionDenied,
    Throttling,
    Network,
    Tls,
    InvalidResponse,
    Unsupported,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthError {
    pub kind: AuthErrorKind,
    pub status: Option<u16>,
    pub code: Option<String>,
    pub message: String,
    pub retry_after_seconds: Option<u64>,
}

impl AuthError {
    pub fn new(kind: AuthErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            status: None,
            code: None,
            message: message.into(),
            retry_after_seconds: None,
        }
    }

    pub fn with_status(mut self, status: u16) -> Self {
        self.status = Some(status);
        self
    }

    pub fn with_code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    pub fn with_retry_after(mut self, seconds: u64) -> Self {
        self.retry_after_seconds = Some(seconds);
        self
    }

    pub fn is_actionable_block(&self) -> bool {
        matches!(
            self.kind,
            AuthErrorKind::MfaRequired
                | AuthErrorKind::ConditionalAccessBlocked
                | AuthErrorKind::ConsentRequired
                | AuthErrorKind::PermissionDenied
                | AuthErrorKind::InvalidCredentials
                | AuthErrorKind::Unsupported
        )
    }
}

impl fmt::Display for AuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for AuthError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessToken {
    pub value: String,
    pub token_type: String,
    pub expires_at: DateTime<Utc>,
}

impl AccessToken {
    pub fn is_expired(&self, now: DateTime<Utc>, skew_seconds: i64) -> bool {
        now + Duration::seconds(skew_seconds.max(0)) >= self.expires_at
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphSite {
    pub id: String,
    pub name: Option<String>,
    pub web_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphList {
    pub id: String,
    pub name: Option<String>,
    pub display_name: Option<String>,
    pub web_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphColumn {
    pub name: String,
    pub display_name: Option<String>,
    pub column_type: String,
    pub read_only: bool,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphListItem {
    pub id: String,
    pub fields: serde_json::Value,
    pub etag: Option<String>,
    #[serde(default)]
    pub removed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PagedResult<T> {
    pub items: Vec<T>,
    pub next_link: Option<String>,
    #[serde(default)]
    pub delta_link: Option<String>,
}

#[async_trait]
pub trait AuthProvider: Send + Sync + fmt::Debug {
    fn name(&self) -> &'static str;
    async fn acquire_token(&self) -> Result<AccessToken, AuthError>;
}

#[async_trait]
pub trait GraphConnector: Send + Sync + fmt::Debug {
    async fn resolve_site(&self, site_url: &str) -> Result<GraphSite, AuthError>;
    async fn resolve_list(&self, site_id: &str, list_name: &str) -> Result<GraphList, AuthError>;
    async fn list_columns(
        &self,
        site_id: &str,
        list_id: &str,
    ) -> Result<Vec<GraphColumn>, AuthError>;
    async fn list_items_page(
        &self,
        site_id: &str,
        list_id: &str,
        next_link: Option<&str>,
        top: u32,
    ) -> Result<PagedResult<GraphListItem>, AuthError>;
    async fn list_items_delta(
        &self,
        site_id: &str,
        list_id: &str,
        delta_link: Option<&str>,
        top: u32,
    ) -> Result<PagedResult<GraphListItem>, AuthError>;
}

#[derive(Debug, Clone)]
pub struct TokenCache {
    token: Option<AccessToken>,
    skew_seconds: i64,
}

impl Default for TokenCache {
    fn default() -> Self {
        Self {
            token: None,
            skew_seconds: 60,
        }
    }
}

impl TokenCache {
    pub fn new(skew_seconds: i64) -> Self {
        Self {
            token: None,
            skew_seconds,
        }
    }

    pub fn get_valid(&self, now: DateTime<Utc>) -> Option<&AccessToken> {
        match &self.token {
            Some(token) if !token.is_expired(now, self.skew_seconds) => Some(token),
            _ => None,
        }
    }

    pub fn store(&mut self, token: AccessToken) {
        self.token = Some(token);
    }

    pub fn clear(&mut self) {
        self.token = None;
    }
}

pub fn classify_graph_status(status: u16, code: Option<&str>) -> AuthErrorKind {
    let code = code.unwrap_or_default().to_ascii_uppercase();
    match status {
        401 => AuthErrorKind::InvalidCredentials,
        403 => AuthErrorKind::PermissionDenied,
        404 => AuthErrorKind::InvalidResponse,
        429 => AuthErrorKind::Throttling,
        500..=599 => AuthErrorKind::Network,
        _ if code.contains("CONSENT") => AuthErrorKind::ConsentRequired,
        _ => AuthErrorKind::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::{AccessToken, AuthError, AuthErrorKind, TokenCache, classify_graph_status};
    use chrono::{Duration, Utc};

    #[test]
    fn token_expiry_uses_skew() {
        let now = Utc::now();
        let token = AccessToken {
            value: "x".to_string(),
            token_type: "Bearer".to_string(),
            expires_at: now + Duration::seconds(30),
        };
        assert!(token.is_expired(now, 60));
        assert!(!token.is_expired(now, 10));
    }

    #[test]
    fn token_cache_returns_only_valid_token() {
        let now = Utc::now();
        let mut cache = TokenCache::new(30);
        cache.store(AccessToken {
            value: "a".to_string(),
            token_type: "Bearer".to_string(),
            expires_at: now + Duration::seconds(10),
        });
        assert!(cache.get_valid(now).is_none());
        cache.store(AccessToken {
            value: "b".to_string(),
            token_type: "Bearer".to_string(),
            expires_at: now + Duration::seconds(120),
        });
        assert_eq!(cache.get_valid(now).map(|t| t.value.as_str()), Some("b"));
        cache.clear();
        assert!(cache.get_valid(now).is_none());
    }

    #[test]
    fn classifies_permission_and_throttling() {
        assert_eq!(
            classify_graph_status(403, Some("accessDenied")),
            AuthErrorKind::PermissionDenied
        );
        assert_eq!(classify_graph_status(429, None), AuthErrorKind::Throttling);
        assert_eq!(
            classify_graph_status(401, None),
            AuthErrorKind::InvalidCredentials
        );
    }

    #[test]
    fn actionable_block_flags() {
        let err = AuthError::new(AuthErrorKind::MfaRequired, "mfa");
        assert!(err.is_actionable_block());
        let err = AuthError::new(AuthErrorKind::Throttling, "slow down");
        assert!(!err.is_actionable_block());
    }
}
