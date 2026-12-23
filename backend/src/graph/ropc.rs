use async_trait::async_trait;
use chrono::{Duration, Utc};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;

use super::{AccessToken, AuthError, AuthErrorKind, AuthProvider};

const DEFAULT_SCOPE: &str = "https://graph.microsoft.com/.default offline_access";

#[derive(Debug, Clone)]
pub struct RopcConfig {
    pub tenant_id: String,
    pub client_id: String,
    pub username: String,
    pub password: SecretString,
    pub scope: String,
    pub authority_base: String,
}

impl RopcConfig {
    pub fn new(
        tenant_id: impl Into<String>,
        client_id: impl Into<String>,
        username: impl Into<String>,
        password: SecretString,
    ) -> Self {
        Self {
            tenant_id: tenant_id.into(),
            client_id: client_id.into(),
            username: username.into(),
            password,
            scope: DEFAULT_SCOPE.to_string(),
            authority_base: "https://login.microsoftonline.com".to_string(),
        }
    }

    fn token_endpoint(&self) -> String {
        format!(
            "{}/{}/oauth2/v2.0/token",
            self.authority_base.trim_end_matches('/'),
            self.tenant_id
        )
    }
}

#[derive(Debug)]
pub struct RopcAuthProvider {
    config: RopcConfig,
    http: reqwest::Client,
}

impl RopcAuthProvider {
    pub fn new(config: RopcConfig) -> Result<Self, AuthError> {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| AuthError::new(AuthErrorKind::Network, e.to_string()))?;
        Ok(Self { config, http })
    }

    #[allow(dead_code)]
    #[cfg(test)]
    fn with_http(config: RopcConfig, http: reqwest::Client) -> Self {
        Self { config, http }
    }
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    token_type: Option<String>,
    expires_in: Option<i64>,
    error: Option<String>,
    error_description: Option<String>,
}

#[async_trait]
impl AuthProvider for RopcAuthProvider {
    fn name(&self) -> &'static str {
        "ropc"
    }

    async fn acquire_token(&self) -> Result<AccessToken, AuthError> {
        let endpoint = self.config.token_endpoint();
        let form = [
            ("grant_type", "password".to_string()),
            ("client_id", self.config.client_id.clone()),
            ("username", self.config.username.clone()),
            ("password", self.config.password.expose_secret().to_string()),
            ("scope", self.config.scope.clone()),
        ];
        let response = self
            .http
            .post(endpoint)
            .form(&form)
            .send()
            .await
            .map_err(classify_reqwest_error)?;

        let status = response.status().as_u16();
        let retry_after_seconds = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        let body: TokenResponse = response.json().await.map_err(|e| {
            AuthError::new(AuthErrorKind::InvalidResponse, e.to_string()).with_status(status)
        })?;

        if (200..300).contains(&status) {
            let access_token = body.access_token.filter(|v| !v.is_empty()).ok_or_else(|| {
                AuthError::new(AuthErrorKind::InvalidResponse, "missing access_token")
                    .with_status(status)
            })?;
            let expires_in = body.expires_in.unwrap_or(3600).max(1);
            let expires_at = Utc::now() + Duration::seconds(expires_in);
            return Ok(AccessToken {
                value: access_token,
                token_type: body.token_type.unwrap_or_else(|| "Bearer".to_string()),
                expires_at,
            });
        }

        let code = body.error.clone();
        let description = body
            .error_description
            .clone()
            .unwrap_or_else(|| "authentication failed".to_string());
        let kind = classify_aadsts_error(code.as_deref(), &description, status);
        let mut err = AuthError::new(kind, redact_description(&description)).with_status(status);
        if let Some(code) = code {
            err = err.with_code(code);
        }
        if let Some(seconds) = retry_after_seconds {
            err = err.with_retry_after(seconds);
        }
        Err(err)
    }
}

fn classify_reqwest_error(err: reqwest::Error) -> AuthError {
    if err.is_timeout() || err.is_connect() {
        return AuthError::new(
            AuthErrorKind::Network,
            "network error contacting identity provider",
        );
    }
    if err.is_request() {
        let msg = err.to_string().to_ascii_lowercase();
        if msg.contains("tls") || msg.contains("ssl") || msg.contains("certificate") {
            return AuthError::new(AuthErrorKind::Tls, "TLS error contacting identity provider");
        }
        return AuthError::new(
            AuthErrorKind::Network,
            "request error contacting identity provider",
        );
    }
    AuthError::new(AuthErrorKind::Unknown, "unexpected identity provider error")
}

pub fn classify_aadsts_error(code: Option<&str>, description: &str, status: u16) -> AuthErrorKind {
    let code = code.unwrap_or_default().to_ascii_uppercase();
    let desc = description.to_ascii_uppercase();
    let hay = format!("{code} {desc}");

    if hay.contains("AADSTS50076")
        || hay.contains("AADSTS50079")
        || hay.contains("AADSTS50158")
        || hay.contains("MFA")
        || hay.contains("MULTI-FACTOR")
    {
        return AuthErrorKind::MfaRequired;
    }
    if hay.contains("AADSTS53003")
        || hay.contains("AADSTS53000")
        || hay.contains("AADSTS50105")
        || hay.contains("CONDITIONAL ACCESS")
    {
        return AuthErrorKind::ConditionalAccessBlocked;
    }
    if hay.contains("AADSTS65001")
        || hay.contains("AADSTS65004")
        || hay.contains("AADSTS7000218")
        || hay.contains("CONSENT")
    {
        return AuthErrorKind::ConsentRequired;
    }
    if hay.contains("AADSTS50126")
        || hay.contains("AADSTS50034")
        || hay.contains("AADSTS50053")
        || hay.contains("AADSTS50055")
        || hay.contains("INVALID_GRANT")
        || status == 400
    {
        // invalid_grant is broad; prefer specific mappings above. Keep as credential failure unless blocked.
        if hay.contains("PASSWORD")
            || hay.contains("CREDENTIAL")
            || hay.contains("ACCOUNT")
            || hay.contains("INVALID_GRANT")
        {
            return AuthErrorKind::InvalidCredentials;
        }
    }
    if hay.contains("AADSTS65002") {
        return AuthErrorKind::Unsupported;
    }
    if status == 429 {
        return AuthErrorKind::Throttling;
    }
    if status == 401 || status == 403 {
        return AuthErrorKind::PermissionDenied;
    }
    AuthErrorKind::Unknown
}

fn redact_description(description: &str) -> String {
    // AADSTS descriptions can include trace/correlation IDs which are fine, but never include secrets.
    // Keep it short and strip newlines.
    let single = description.replace(['\r', '\n'], " ");
    let trimmed = single.trim();
    if trimmed.chars().count() > 240 {
        format!("{}...", trimmed.chars().take(240).collect::<String>())
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{classify_aadsts_error, redact_description};
    use crate::graph::AuthErrorKind;

    #[test]
    fn classifies_mfa() {
        assert_eq!(
            classify_aadsts_error(Some("invalid_grant"), "AADSTS50076: MFA required", 400),
            AuthErrorKind::MfaRequired
        );
    }

    #[test]
    fn classifies_conditional_access() {
        assert_eq!(
            classify_aadsts_error(
                Some("invalid_grant"),
                "AADSTS53003: blocked by conditional access",
                400
            ),
            AuthErrorKind::ConditionalAccessBlocked
        );
    }

    #[test]
    fn classifies_consent_required() {
        assert_eq!(
            classify_aadsts_error(Some("invalid_grant"), "AADSTS65001 consent required", 400),
            AuthErrorKind::ConsentRequired
        );
    }

    #[test]
    fn classifies_invalid_credentials() {
        assert_eq!(
            classify_aadsts_error(
                Some("invalid_grant"),
                "AADSTS50126 Error validating credentials",
                400
            ),
            AuthErrorKind::InvalidCredentials
        );
    }

    #[test]
    fn classifies_first_party_client_as_unsupported() {
        assert_eq!(
            classify_aadsts_error(
                Some("invalid_client"),
                "AADSTS65002: preauthorization required",
                400
            ),
            AuthErrorKind::Unsupported
        );
    }

    #[test]
    fn redaction_truncates() {
        let long = "a".repeat(300);
        let redacted = redact_description(&long);
        assert!(redacted.len() <= 243);
        assert!(redacted.ends_with("..."));
    }

    #[test]
    fn redaction_truncates_multibyte_text_safely() {
        let long = "é".repeat(300);
        let redacted = redact_description(&long);
        assert!(redacted.ends_with("..."));
        assert_eq!(redacted.chars().filter(|c| *c == 'é').count(), 240);
    }
}
