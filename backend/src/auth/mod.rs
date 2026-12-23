use std::sync::Arc;

use axum::extract::{FromRef, FromRequestParts, State};
use axum::http::header::{COOKIE, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode, request::Parts};
use axum::response::{IntoResponse, Response};
use axum::{
    Json, Router,
    routing::{get, post},
};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::RngCore;
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::repositories::{audit, login_attempts, rbac, sessions, users};
use crate::security::{EncryptionKey, verify_password};

const SESSION_COOKIE: &str = "lb_session";
const CSRF_HEADER: &str = "x-csrf-token";
const LOGIN_WINDOW_MINUTES: i64 = 15;
const MAX_LOGIN_FAILURES: i64 = 10;
const MAX_LOGIN_FAILURES_PER_IP: i64 = 50;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub session_ttl_hours: i64,
    pub cookie_secure: bool,
    pub encryption_key: Arc<EncryptionKey>,
    pub graph_tenant_id: Option<String>,
    pub graph_client_id: Option<String>,
    pub graph_authority: String,
    pub graph_base_url: String,
}

pub type AuthState = AppState;

#[derive(Debug, Serialize)]
pub struct MeResponse {
    pub id: Uuid,
    pub email: String,
    pub is_superadmin: bool,
    pub permissions: Vec<String>,
    pub csrf_token: String,
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Clone, Debug)]
pub struct AuthUser {
    pub id: Uuid,
    pub email: String,
    pub is_superadmin: bool,
    pub permissions: Vec<String>,
    pub session_id: Uuid,
    pub csrf_token: String,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/me", get(me))
        .route("/api/admin/ping", get(admin_ping))
}

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn parse_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let mut kv = part.trim().splitn(2, '=');
        let k = kv.next()?.trim();
        let v = kv.next()?.trim();
        if k == name {
            return Some(v.to_string());
        }
    }
    None
}

fn session_cookie(token: &str, secure: bool, max_age_hours: i64) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!(
        "{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{}",
        max_age_hours * 3600,
        secure
    )
}

fn clear_session_cookie(secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!(
        "{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{}",
        secure
    )
}

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({"error":"unauthorized"})),
    )
        .into_response()
}

fn forbidden() -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(serde_json::json!({"error":"forbidden"})),
    )
        .into_response()
}

async fn load_auth_user(pool: &PgPool, token: &str) -> Result<Option<AuthUser>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    let session = match sessions::find_active_by_token(&mut conn, token).await? {
        Some(s) => s,
        None => return Ok(None),
    };
    let user = match users::find_by_id(&mut conn, session.user_id).await? {
        Some(u) if u.is_active => u,
        _ => return Ok(None),
    };
    let is_superadmin = rbac::user_is_superadmin(&mut conn, user.id).await?;
    let permissions = if is_superadmin {
        rbac::PERMISSIONS
            .iter()
            .map(|(c, _)| (*c).to_string())
            .collect()
    } else {
        rbac::user_permissions(&mut conn, user.id).await?
    };
    let _ = sessions::touch(&mut conn, session.id).await;
    Ok(Some(AuthUser {
        id: user.id,
        email: user.email,
        is_superadmin,
        permissions,
        session_id: session.id,
        csrf_token: session.csrf_token,
    }))
}

impl<S> FromRequestParts<S> for AuthUser
where
    AuthState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let auth_state = AuthState::from_ref(state);
        let token = parse_cookie(&parts.headers, SESSION_COOKIE).ok_or_else(unauthorized)?;
        let user = load_auth_user(&auth_state.pool, &token)
            .await
            .map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({"error":"internal"})),
                )
                    .into_response()
            })?;
        user.ok_or_else(unauthorized)
    }
}

pub fn has_permission(user: &AuthUser, permission: &str) -> bool {
    user.is_superadmin || user.permissions.iter().any(|p| p == permission)
}

pub fn require_permission(user: &AuthUser, permission: &str) -> Result<(), Response> {
    if has_permission(user, permission) {
        Ok(())
    } else {
        Err(forbidden())
    }
}

pub fn require_csrf(headers: &HeaderMap, user: &AuthUser) -> Result<(), Response> {
    let provided = headers
        .get(CSRF_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !provided.is_empty() && provided == user.csrf_token {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({"error":"csrf_invalid"})),
        )
            .into_response())
    }
}

fn extract_client_ip(headers: &HeaderMap) -> Option<String> {
    if let Some(ip) = headers
        .get("x-real-ip")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<std::net::IpAddr>().ok())
    {
        return Some(ip.to_string());
    }
    headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next_back())
        .and_then(|value| value.trim().parse::<std::net::IpAddr>().ok())
        .map(|ip| ip.to_string())
}

fn rate_limited_response() -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        Json(serde_json::json!({"error":"rate_limited"})),
    )
        .into_response()
}

async fn login(
    State(state): State<AuthState>,
    headers: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> Response {
    let email = payload.email.trim().to_ascii_lowercase();
    if email.is_empty() || payload.password.is_empty() {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({"error":"invalid_credentials"})),
        )
            .into_response();
    }
    let ip = extract_client_ip(&headers);
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error":"internal"})),
            )
                .into_response();
        }
    };
    if sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)")
        .bind(&email)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error":"internal"})),
        )
            .into_response();
    }
    let failures = login_attempts::recent_failures(&mut tx, &email, LOGIN_WINDOW_MINUTES)
        .await
        .unwrap_or(0);
    let ip_failures = if let Some(ip) = ip.as_deref() {
        login_attempts::recent_failures_by_ip(&mut tx, ip, LOGIN_WINDOW_MINUTES)
            .await
            .unwrap_or(0)
    } else {
        0
    };
    if failures >= MAX_LOGIN_FAILURES || ip_failures >= MAX_LOGIN_FAILURES_PER_IP {
        let _ = audit::append(
            &mut tx,
            None,
            "auth.login_rate_limited",
            Some("user_email"),
            Some(&email),
            Some(&serde_json::json!({"email_failures": failures, "ip_failures": ip_failures})),
        )
        .await;
        let _ = tx.commit().await;
        return rate_limited_response();
    }
    let user = match users::find_auth_by_email(&mut tx, &email).await {
        Ok(u) => u,
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error":"internal"})),
            )
                .into_response();
        }
    };
    let ok = match &user {
        Some(u) if u.is_active => verify_password(
            &SecretString::from(payload.password.clone()),
            &u.password_hash,
        ),
        _ => false,
    };
    let _ = login_attempts::record(&mut tx, &email, ip.as_deref(), ok).await;
    if !ok {
        let _ = audit::append(
            &mut tx,
            user.as_ref().map(|u| u.id),
            "auth.login_failed",
            Some("user_email"),
            Some(&email),
            None,
        )
        .await;
        let _ = tx.commit().await;
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({"error":"invalid_credentials"})),
        )
            .into_response();
    }
    let user = user.unwrap();
    let token = random_token();
    let csrf = random_token();
    let session = match sessions::create_session(
        &mut tx,
        user.id,
        &token,
        &csrf,
        state.session_ttl_hours,
        ip.as_deref(),
        headers.get("user-agent").and_then(|v| v.to_str().ok()),
    )
    .await
    {
        Ok(s) => s,
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error":"internal"})),
            )
                .into_response();
        }
    };
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "auth.login_succeeded",
        Some("session"),
        Some(&session.id.to_string()),
        None,
    )
    .await;
    if tx.commit().await.is_err() {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error":"internal"})),
        )
            .into_response();
    }
    let mut resp = Json(serde_json::json!({"ok":true})).into_response();
    if let Ok(v) = HeaderValue::from_str(&session_cookie(
        &token,
        state.cookie_secure,
        state.session_ttl_hours,
    )) {
        resp.headers_mut().append(SET_COOKIE, v);
    }
    resp
}

async fn logout(State(state): State<AuthState>, headers: HeaderMap) -> Response {
    let token = parse_cookie(&headers, SESSION_COOKIE);
    if let Some(token) = token
        && let Ok(mut conn) = state.pool.acquire().await
        && let Ok(Some(session)) = sessions::find_active_by_token(&mut conn, &token).await
    {
        let csrf_ok = headers
            .get(CSRF_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(|v| v == session.csrf_token)
            .unwrap_or(false);
        if csrf_ok {
            let _ = sessions::revoke(&mut conn, session.id).await;
            let _ = audit::append(
                &mut conn,
                Some(session.user_id),
                "auth.logout",
                Some("session"),
                Some(&session.id.to_string()),
                None,
            )
            .await;
        }
    }
    let mut resp = Json(serde_json::json!({"ok":true})).into_response();
    if let Ok(v) = HeaderValue::from_str(&clear_session_cookie(state.cookie_secure)) {
        resp.headers_mut().append(SET_COOKIE, v);
    }
    resp
}

async fn me(user: AuthUser) -> Json<MeResponse> {
    Json(MeResponse {
        id: user.id,
        email: user.email,
        is_superadmin: user.is_superadmin,
        permissions: user.permissions,
        csrf_token: user.csrf_token,
    })
}

async fn admin_ping(user: AuthUser) -> Response {
    if let Err(resp) = require_permission(&user, "users.manage") {
        return resp;
    }
    (StatusCode::OK, Json(serde_json::json!({"ok":true}))).into_response()
}

#[cfg(test)]
mod tests {
    use super::{AuthUser, has_permission, require_permission};
    use uuid::Uuid;

    fn user(is_superadmin: bool, permissions: &[&str]) -> AuthUser {
        AuthUser {
            id: Uuid::nil(),
            email: "user@example.test".to_string(),
            is_superadmin,
            permissions: permissions.iter().map(|p| (*p).to_string()).collect(),
            session_id: Uuid::nil(),
            csrf_token: "csrf".to_string(),
        }
    }

    #[test]
    fn superadmin_has_every_permission() {
        let user = user(true, &[]);
        assert!(has_permission(&user, "users.manage"));
        assert!(require_permission(&user, "settings.manage").is_ok());
    }

    #[test]
    fn granted_permission_is_allowed() {
        let user = user(false, &["dashboard.read"]);
        assert!(has_permission(&user, "dashboard.read"));
        assert!(require_permission(&user, "dashboard.read").is_ok());
    }

    #[test]
    fn missing_permission_is_denied() {
        let user = user(false, &["dashboard.read"]);
        assert!(!has_permission(&user, "users.manage"));
        let response = require_permission(&user, "users.manage").expect_err("denied");
        assert_eq!(response.status(), 403);
    }
}
