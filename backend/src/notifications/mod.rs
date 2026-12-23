use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{
    Json, Router,
    routing::{get, post, put},
};
use chrono::{DateTime, Utc};
use lettre::message::Message;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{SmtpTransport, Transport};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgConnection, PgPool};
use url::Url;
use uuid::Uuid;

use crate::auth::{AppState, AuthUser, require_csrf, require_permission};
use crate::repositories::audit;
use crate::security::{EncryptedCredential, EncryptionKey, decrypt_credential, encrypt_credential};

const MAX_ATTEMPTS: i32 = 5;
const CLAIM_LEASE_SECONDS: i64 = 60;
const MAX_ERROR_CHARS: usize = 500;

#[derive(Clone)]
pub struct NotificationWorker {
    pub pool: PgPool,
    pub encryption_key: Arc<EncryptionKey>,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/notifications/channels",
            get(list_channels).post(create_channel),
        )
        .route(
            "/api/notifications/channels/{id}",
            put(update_channel).delete(delete_channel),
        )
        .route("/api/notifications/channels/{id}/test", post(test_channel))
        .route("/api/notifications/events", get(list_events))
}

fn error(status: StatusCode, code: &'static str, message: impl Into<String>) -> Response {
    (
        status,
        Json(json!({"error": code, "message": message.into()})),
    )
        .into_response()
}

fn internal(message: impl Into<String>) -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal", message)
}

fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "not_found", "channel not found")
}

#[derive(FromRow)]
struct ChannelRow {
    id: Uuid,
    name: String,
    channel_type: String,
    config_ciphertext: Vec<u8>,
    config_nonce: Vec<u8>,
    config_tag: Vec<u8>,
    key_version: String,
    is_enabled: bool,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    last_tested_at: Option<DateTime<Utc>>,
    last_test_status: Option<String>,
}

impl ChannelRow {
    fn encrypted(&self) -> EncryptedCredential {
        EncryptedCredential {
            ciphertext: self.config_ciphertext.clone(),
            nonce: self.config_nonce.clone(),
            tag: self.config_tag.clone(),
            key_version: self.key_version.clone(),
        }
    }
}

#[derive(Serialize)]
struct ChannelSummary {
    id: Uuid,
    name: String,
    channel_type: String,
    is_enabled: bool,
    config_summary: Value,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    last_tested_at: Option<DateTime<Utc>>,
    last_test_status: Option<String>,
}

#[derive(Deserialize)]
struct CreateChannelInput {
    name: String,
    channel_type: String,
    config: Value,
    #[serde(default)]
    is_enabled: Option<bool>,
}

#[derive(Deserialize)]
struct UpdateChannelInput {
    name: Option<String>,
    #[serde(default)]
    is_enabled: Option<bool>,
    #[serde(default)]
    config: Option<Value>,
}

#[derive(Deserialize)]
struct EventsQuery {
    limit: Option<u32>,
}

#[derive(FromRow, Serialize)]
struct EventSummary {
    id: Uuid,
    channel_id: Option<Uuid>,
    channel_name: Option<String>,
    event_type: String,
    severity: String,
    status: String,
    attempts: i32,
    last_error: Option<String>,
    created_at: DateTime<Utc>,
    sent_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WebhookConfig {
    url: String,
}

fn default_tls() -> String {
    "starttls".to_string()
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct EmailConfig {
    smtp_host: String,
    smtp_port: u16,
    #[serde(default = "default_tls")]
    tls: String,
    from: String,
    to: Vec<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    password: Option<String>,
}

fn valid_email(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty()
        && !value.chars().any(char::is_whitespace)
        && value.matches('@').count() == 1
        && value.split('@').all(|part| !part.is_empty())
}

fn private_hosts_allowed() -> bool {
    matches!(
        std::env::var("LISTBRIDGE_NOTIFICATION_ALLOW_PRIVATE_HOSTS")
            .ok()
            .as_deref(),
        Some("1" | "true" | "TRUE" | "yes" | "YES")
    )
}

fn parse_host_ip(host: &str) -> Option<std::net::IpAddr> {
    host.trim_matches(['[', ']']).parse().ok()
}

fn is_blocked_ip(ip: std::net::IpAddr, allow_loopback: bool) -> bool {
    let allow_private = private_hosts_allowed();
    match ip {
        std::net::IpAddr::V4(v4) => {
            let octets = v4.octets();
            let cgnat = octets[0] == 100 && (octets[1] & 0xc0) == 64;
            (v4.is_loopback() && !(allow_loopback || allow_private))
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.is_broadcast()
                || (!allow_private && (v4.is_private() || cgnat))
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_blocked_ip(std::net::IpAddr::V4(v4), allow_loopback);
            }
            let segments = v6.segments();
            let unique_local = (segments[0] & 0xfe00) == 0xfc00;
            let link_local = (segments[0] & 0xffc0) == 0xfe80;
            (v6.is_loopback() && !(allow_loopback || allow_private))
                || v6.is_unspecified()
                || v6.is_multicast()
                || link_local
                || (!allow_private && unique_local)
        }
    }
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || parse_host_ip(host).is_some_and(|ip| ip.is_loopback())
}

async fn validate_host_resolution(
    host: &str,
    port: u16,
    allow_loopback: bool,
    code: &'static str,
) -> Result<(), String> {
    if let Some(ip) = parse_host_ip(host) {
        return if is_blocked_ip(ip, allow_loopback) {
            Err(code.to_string())
        } else {
            Ok(())
        };
    }
    let addresses: Vec<_> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| code.to_string())?
        .collect();
    if addresses.is_empty() {
        return Err(code.to_string());
    }
    if addresses
        .iter()
        .any(|address| is_blocked_ip(address.ip(), allow_loopback))
    {
        return Err(code.to_string());
    }
    Ok(())
}

fn validate_channel_config(channel_type: &str, config: &Value) -> Result<(), String> {
    match channel_type {
        "webhook" => {
            let parsed: WebhookConfig = serde_json::from_value(config.clone())
                .map_err(|_| "invalid_webhook_config".to_string())?;
            let url =
                Url::parse(parsed.url.trim()).map_err(|_| "invalid_webhook_url".to_string())?;
            if !matches!(url.scheme(), "http" | "https") {
                return Err("webhook_url_must_use_http_or_https".to_string());
            }
            if url.host_str().is_none() || url.username() != "" || url.password().is_some() {
                return Err("invalid_webhook_url".to_string());
            }
            if url.fragment().is_some() {
                return Err("webhook_url_must_not_have_fragment".to_string());
            }
            let host = url.host_str().unwrap_or_default();
            let loopback_host = is_loopback_host(host);
            if url.scheme() == "http" && !loopback_host {
                return Err("webhook_http_requires_localhost".to_string());
            }
            let allow_loopback = url.scheme() == "http" && loopback_host;
            if let Some(ip) = parse_host_ip(host)
                && is_blocked_ip(ip, allow_loopback)
            {
                return Err("webhook_host_not_allowed".to_string());
            }
            Ok(())
        }
        "email" => {
            let parsed: EmailConfig = serde_json::from_value(config.clone())
                .map_err(|_| "invalid_email_config".to_string())?;
            let host = parsed.smtp_host.trim();
            if host.is_empty()
                || parsed.smtp_port == 0
                || host
                    .chars()
                    .any(|character| character.is_whitespace() || character.is_control())
                || host.contains('/')
            {
                return Err("invalid_smtp_host".to_string());
            }
            if let Some(ip) = parse_host_ip(host)
                && is_blocked_ip(ip, false)
            {
                return Err("smtp_host_not_allowed".to_string());
            }
            if !matches!(parsed.tls.as_str(), "starttls" | "none") {
                return Err("invalid_smtp_tls".to_string());
            }
            if !valid_email(&parsed.from) {
                return Err("invalid_email_sender".to_string());
            }
            if parsed.to.is_empty() || parsed.to.iter().any(|value| !valid_email(value)) {
                return Err("invalid_email_recipient".to_string());
            }
            if parsed.password.is_some() && parsed.username.as_deref().unwrap_or("").is_empty() {
                return Err("smtp_username_required".to_string());
            }
            if parsed.tls == "none" && parsed.password.is_some() {
                return Err("smtp_auth_requires_tls".to_string());
            }
            Ok(())
        }
        _ => Err("unsupported_channel_type".to_string()),
    }
}

fn config_summary(channel_type: &str, config: &Value) -> Value {
    match channel_type {
        "webhook" => {
            let parsed: Option<WebhookConfig> = serde_json::from_value(config.clone()).ok();
            let url = parsed
                .as_ref()
                .and_then(|value| Url::parse(&value.url).ok());
            json!({
                "scheme": url.as_ref().map(Url::scheme),
                "host": url.as_ref().and_then(Url::host_str),
            })
        }
        "email" => {
            let parsed: Option<EmailConfig> = serde_json::from_value(config.clone()).ok();
            match parsed {
                Some(value) => json!({
                    "smtp_host": value.smtp_host,
                    "smtp_port": value.smtp_port,
                    "tls": value.tls,
                    "from": value.from,
                    "to": value.to,
                    "has_password": value.password.is_some(),
                }),
                None => json!({}),
            }
        }
        _ => json!({}),
    }
}

fn encrypt_config(key: &EncryptionKey, config: &Value) -> Result<EncryptedCredential, Response> {
    let serialized = serde_json::to_string(config)
        .map_err(|_| internal("failed to serialize notification config"))?;
    encrypt_credential(&SecretString::from(serialized), key)
        .map_err(|_| internal("failed to encrypt notification config"))
}

fn decrypt_config(key: &EncryptionKey, encrypted: &EncryptedCredential) -> Result<Value, Response> {
    let secret = decrypt_credential(encrypted, key)
        .map_err(|_| internal("failed to decrypt notification config"))?;
    serde_json::from_str(secret.expose_secret())
        .map_err(|_| internal("invalid stored notification config"))
}

async fn list_channels(State(state): State<AppState>, user: AuthUser) -> Response {
    if let Err(response) = require_permission(&user, "notifications.manage") {
        return response;
    }
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => return internal("database unavailable"),
    };
    let rows: Vec<ChannelRow> = match sqlx::query_as(
        r#"
        SELECT id, name, channel_type, config_ciphertext, config_nonce, config_tag,
               key_version, is_enabled, created_at, updated_at, last_tested_at, last_test_status
        FROM notification_channels
        ORDER BY name
        "#,
    )
    .fetch_all(&mut *conn)
    .await
    {
        Ok(rows) => rows,
        Err(_) => return internal("failed to load notification channels"),
    };
    let mut summaries = Vec::with_capacity(rows.len());
    for row in rows {
        let config = match decrypt_config(&state.encryption_key, &row.encrypted()) {
            Ok(config) => config,
            Err(response) => return response,
        };
        summaries.push(ChannelSummary {
            id: row.id,
            name: row.name,
            channel_type: row.channel_type.clone(),
            is_enabled: row.is_enabled,
            config_summary: config_summary(&row.channel_type, &config),
            created_at: row.created_at,
            updated_at: row.updated_at,
            last_tested_at: row.last_tested_at,
            last_test_status: row.last_test_status,
        });
    }
    Json(summaries).into_response()
}

async fn create_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Json(input): Json<CreateChannelInput>,
) -> Response {
    if let Err(response) = require_permission(&user, "notifications.manage") {
        return response;
    }
    if let Err(response) = require_csrf(&headers, &user) {
        return response;
    }
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_name",
            "name must be 1-100 characters",
        );
    }
    if let Err(message) = validate_channel_config(&input.channel_type, &input.config) {
        return error(StatusCode::BAD_REQUEST, "invalid_config", message);
    }
    let encrypted = match encrypt_config(&state.encryption_key, &input.config) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal("database unavailable"),
    };
    let id: Uuid = match sqlx::query_scalar(
        r#"
        INSERT INTO notification_channels (
            name, channel_type, config_ciphertext, config_nonce, config_tag, key_version, is_enabled
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        RETURNING id
        "#,
    )
    .bind(name)
    .bind(&input.channel_type)
    .bind(encrypted.ciphertext.as_slice())
    .bind(encrypted.nonce.as_slice())
    .bind(encrypted.tag.as_slice())
    .bind(&encrypted.key_version)
    .bind(input.is_enabled.unwrap_or(true))
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        Err(sqlx::Error::Database(err)) if err.is_unique_violation() => {
            return error(
                StatusCode::CONFLICT,
                "channel_name_exists",
                "notification channel name already exists",
            );
        }
        Err(_) => return internal("failed to create notification channel"),
    };
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "notification_channel.created",
        Some("notification_channel"),
        Some(&id.to_string()),
        Some(&json!({"name": name, "channel_type": input.channel_type})),
    )
    .await;
    match tx.commit().await {
        Ok(()) => (StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
        Err(_) => internal("failed to commit notification channel"),
    }
}

async fn update_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(input): Json<UpdateChannelInput>,
) -> Response {
    if let Err(response) = require_permission(&user, "notifications.manage") {
        return response;
    }
    if let Err(response) = require_csrf(&headers, &user) {
        return response;
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal("database unavailable"),
    };
    let row: Option<ChannelRow> = match sqlx::query_as(
        r#"
        SELECT id, name, channel_type, config_ciphertext, config_nonce, config_tag,
               key_version, is_enabled, created_at, updated_at, last_tested_at, last_test_status
        FROM notification_channels WHERE id = $1 FOR UPDATE
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(_) => return internal("failed to load notification channel"),
    };
    let Some(row) = row else {
        return not_found();
    };
    let name = match input.name {
        Some(name) => {
            let name = name.trim().to_string();
            if name.is_empty() || name.chars().count() > 100 {
                return error(
                    StatusCode::BAD_REQUEST,
                    "invalid_name",
                    "name must be 1-100 characters",
                );
            }
            name
        }
        None => row.name.clone(),
    };
    let encrypted = match input.config.as_ref() {
        Some(config) => {
            if let Err(message) = validate_channel_config(&row.channel_type, config) {
                return error(StatusCode::BAD_REQUEST, "invalid_config", message);
            }
            match encrypt_config(&state.encryption_key, config) {
                Ok(value) => Some(value),
                Err(response) => return response,
            }
        }
        None => None,
    };
    let is_enabled = input.is_enabled.unwrap_or(row.is_enabled);
    if let Err(err) = sqlx::query(
        r#"
        UPDATE notification_channels
        SET name = $2,
            is_enabled = $3,
            config_ciphertext = COALESCE($4, config_ciphertext),
            config_nonce = COALESCE($5, config_nonce),
            config_tag = COALESCE($6, config_tag),
            key_version = COALESCE($7, key_version)
        WHERE id = $1
        "#,
    )
    .bind(id)
    .bind(&name)
    .bind(is_enabled)
    .bind(encrypted.as_ref().map(|value| value.ciphertext.as_slice()))
    .bind(encrypted.as_ref().map(|value| value.nonce.as_slice()))
    .bind(encrypted.as_ref().map(|value| value.tag.as_slice()))
    .bind(encrypted.as_ref().map(|value| value.key_version.as_str()))
    .execute(&mut *tx)
    .await
    {
        if let sqlx::Error::Database(db_err) = &err
            && db_err.is_unique_violation()
        {
            return error(
                StatusCode::CONFLICT,
                "channel_name_exists",
                "notification channel name already exists",
            );
        }
        return internal("failed to update notification channel");
    }
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "notification_channel.updated",
        Some("notification_channel"),
        Some(&id.to_string()),
        Some(&json!({
            "name": name,
            "is_enabled": is_enabled,
            "config_changed": encrypted.is_some(),
        })),
    )
    .await;
    match tx.commit().await {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(_) => internal("failed to commit notification channel"),
    }
}

async fn delete_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(response) = require_permission(&user, "notifications.manage") {
        return response;
    }
    if let Err(response) = require_csrf(&headers, &user) {
        return response;
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal("database unavailable"),
    };
    let deleted: Option<(String, String)> = match sqlx::query_as(
        "DELETE FROM notification_channels WHERE id = $1 RETURNING name, channel_type",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(_) => return internal("failed to delete notification channel"),
    };
    let Some((name, channel_type)) = deleted else {
        return not_found();
    };
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "notification_channel.deleted",
        Some("notification_channel"),
        Some(&id.to_string()),
        Some(&json!({"name": name, "channel_type": channel_type})),
    )
    .await;
    match tx.commit().await {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(_) => internal("failed to commit notification channel deletion"),
    }
}

async fn test_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(response) = require_permission(&user, "notifications.manage") {
        return response;
    }
    if let Err(response) = require_csrf(&headers, &user) {
        return response;
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal("database unavailable"),
    };
    let name: Option<String> =
        match sqlx::query_scalar("SELECT name FROM notification_channels WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
        {
            Ok(name) => name,
            Err(_) => return internal("failed to load notification channel"),
        };
    let Some(name) = name else {
        return not_found();
    };
    let event_id: Uuid = match sqlx::query_scalar(
        r#"
        INSERT INTO notification_events (channel_id, event_type, payload, dedupe_key, severity)
        VALUES ($1, 'channel.test', $2, $3, 'info')
        RETURNING id
        "#,
    )
    .bind(id)
    .bind(json!({"message": "ListBridge test notification", "channel_name": name}))
    .bind(format!("channel-test:{id}:{}", Uuid::new_v4()))
    .fetch_one(&mut *tx)
    .await
    {
        Ok(event_id) => event_id,
        Err(_) => return internal("failed to queue test notification"),
    };
    let _ = sqlx::query(
        "UPDATE notification_channels SET last_tested_at = now(), last_test_status = 'queued' WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await;
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "notification_channel.test_queued",
        Some("notification_channel"),
        Some(&id.to_string()),
        Some(&json!({"event_id": event_id})),
    )
    .await;
    match tx.commit().await {
        Ok(()) => Json(json!({"event_id": event_id})).into_response(),
        Err(_) => internal("failed to commit test notification"),
    }
}

async fn list_events(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<EventsQuery>,
) -> Response {
    if let Err(response) = require_permission(&user, "notifications.manage") {
        return response;
    }
    let limit = i64::from(query.limit.unwrap_or(20).clamp(1, 100));
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => return internal("database unavailable"),
    };
    let events: Vec<EventSummary> = match sqlx::query_as(
        r#"
        SELECT e.id, e.channel_id, c.name AS channel_name, e.event_type, e.severity,
               e.status, e.attempts, e.last_error, e.created_at, e.sent_at
        FROM notification_events e
        LEFT JOIN notification_channels c ON c.id = e.channel_id
        ORDER BY e.created_at DESC
        LIMIT $1
        "#,
    )
    .bind(limit)
    .fetch_all(&mut *conn)
    .await
    {
        Ok(events) => events,
        Err(_) => return internal("failed to load notification events"),
    };
    Json(events).into_response()
}

pub async fn enqueue_sync_event(
    conn: &mut PgConnection,
    connection_id: Uuid,
    run_id: Uuid,
    event_type: &str,
    severity: &str,
    error_code: Option<&str>,
) -> Result<u64, sqlx::Error> {
    let connection_name: Option<String> =
        sqlx::query_scalar("SELECT name FROM sharepoint_connections WHERE id = $1")
            .bind(connection_id)
            .fetch_optional(&mut *conn)
            .await?;
    let payload = json!({
        "connection_id": connection_id,
        "connection_name": connection_name,
        "run_id": run_id,
        "error_code": error_code,
    });
    enqueue_for_enabled_channels(
        conn,
        event_type,
        &payload,
        &format!("{event_type}:{run_id}"),
        severity,
    )
    .await
}

async fn enqueue_for_enabled_channels(
    conn: &mut PgConnection,
    event_type: &str,
    payload: &Value,
    dedupe_key: &str,
    severity: &str,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        r#"
        INSERT INTO notification_events (channel_id, event_type, payload, dedupe_key, severity)
        SELECT id, $1, $2, $3, $4
        FROM notification_channels
        WHERE is_enabled
        ON CONFLICT DO NOTHING
        "#,
    )
    .bind(event_type)
    .bind(payload)
    .bind(dedupe_key)
    .bind(severity)
    .execute(&mut *conn)
    .await?;
    Ok(result.rows_affected())
}

#[derive(FromRow)]
struct DueEvent {
    id: Uuid,
    channel_id: Option<Uuid>,
    event_type: String,
    severity: String,
    payload: Value,
    attempts: i32,
    created_at: DateTime<Utc>,
}

async fn claim_next(pool: &PgPool) -> Result<Option<DueEvent>, sqlx::Error> {
    sqlx::query_as(
        r#"
        UPDATE notification_events
        SET attempts = attempts + 1,
            next_attempt_at = now() + make_interval(secs => $1),
            updated_at = now()
        WHERE id = (
            SELECT id FROM notification_events
            WHERE status = 'pending' AND next_attempt_at <= now()
            ORDER BY created_at
            FOR UPDATE SKIP LOCKED
            LIMIT 1
        )
        RETURNING id, channel_id, event_type, severity, payload, attempts, created_at
        "#,
    )
    .bind(CLAIM_LEASE_SECONDS as f64)
    .fetch_optional(pool)
    .await
}

#[derive(FromRow)]
struct SendChannel {
    name: String,
    channel_type: String,
    config_ciphertext: Vec<u8>,
    config_nonce: Vec<u8>,
    config_tag: Vec<u8>,
    key_version: String,
    is_enabled: bool,
}

async fn deliver(
    pool: &PgPool,
    encryption_key: &EncryptionKey,
    event: &DueEvent,
) -> Result<(), String> {
    let Some(channel_id) = event.channel_id else {
        return Err("channel_missing".to_string());
    };
    let mut conn = pool.acquire().await.map_err(|_| "database_unavailable")?;
    let channel: Option<SendChannel> = sqlx::query_as(
        r#"
        SELECT name, channel_type, config_ciphertext, config_nonce, config_tag, key_version, is_enabled
        FROM notification_channels WHERE id = $1
        "#,
    )
    .bind(channel_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|_| "channel_query_failed")?;
    drop(conn);
    let Some(channel) = channel else {
        return Err("channel_missing".to_string());
    };
    if !channel.is_enabled {
        return Err("channel_disabled".to_string());
    }
    let secret = decrypt_credential(
        &EncryptedCredential {
            ciphertext: channel.config_ciphertext,
            nonce: channel.config_nonce,
            tag: channel.config_tag,
            key_version: channel.key_version,
        },
        encryption_key,
    )
    .map_err(|_| "channel_decrypt_failed")?;
    let config: Value =
        serde_json::from_str(secret.expose_secret()).map_err(|_| "channel_config_invalid")?;

    match channel.channel_type.as_str() {
        "webhook" => send_webhook(&config, event).await,
        "email" => send_email(&config, &channel.name, event).await,
        _ => Err("unsupported_channel_type".to_string()),
    }
}

async fn send_webhook(config: &Value, event: &DueEvent) -> Result<(), String> {
    let parsed: WebhookConfig =
        serde_json::from_value(config.clone()).map_err(|_| "webhook_config_invalid")?;
    let url = Url::parse(parsed.url.trim()).map_err(|_| "webhook_url_invalid")?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("webhook_url_invalid".to_string());
    }
    let host = url.host_str().ok_or("webhook_url_invalid")?;
    let loopback_host = is_loopback_host(host);
    if url.scheme() == "http" && !loopback_host {
        return Err("webhook_http_requires_localhost".to_string());
    }
    let port = url
        .port_or_known_default()
        .unwrap_or(if url.scheme() == "http" { 80 } else { 443 });
    validate_host_resolution(
        host,
        port,
        url.scheme() == "http" && loopback_host,
        "webhook_host_not_allowed",
    )
    .await?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "webhook_client_failed")?;
    let response = client
        .post(url)
        .json(&json!({
            "event_id": event.id,
            "event_type": event.event_type,
            "severity": event.severity,
            "occurred_at": event.created_at,
            "data": event.payload,
        }))
        .send()
        .await
        .map_err(|_| "webhook_request_failed")?;
    if !response.status().is_success() {
        return Err(format!("webhook_http_{}", response.status().as_u16()));
    }
    Ok(())
}

async fn send_email(config: &Value, channel_name: &str, event: &DueEvent) -> Result<(), String> {
    let parsed: EmailConfig =
        serde_json::from_value(config.clone()).map_err(|_| "email_config_invalid")?;
    validate_host_resolution(
        parsed.smtp_host.trim(),
        parsed.smtp_port,
        false,
        "smtp_host_not_allowed",
    )
    .await?;
    let subject = format!("[ListBridge] {} ({})", event.event_type, channel_name);
    let body = serde_json::to_string_pretty(&json!({
        "event_type": event.event_type,
        "severity": event.severity,
        "occurred_at": event.created_at,
        "data": event.payload,
    }))
    .map_err(|_| "email_payload_invalid")?;
    tokio::task::spawn_blocking(move || send_email_blocking(&parsed, &subject, &body))
        .await
        .map_err(|_| "email_task_failed")?
}

fn send_email_blocking(config: &EmailConfig, subject: &str, body: &str) -> Result<(), String> {
    let mut builder = Message::builder()
        .from(config.from.parse().map_err(|_| "email_sender_invalid")?)
        .subject(subject);
    for recipient in &config.to {
        builder = builder.to(recipient.parse().map_err(|_| "email_recipient_invalid")?);
    }
    let message = builder
        .body(body.to_string())
        .map_err(|_| "email_message_invalid")?;
    let mut transport = if config.tls == "starttls" {
        SmtpTransport::relay(&config.smtp_host).map_err(|_| "smtp_transport_invalid")?
    } else {
        SmtpTransport::builder_dangerous(&config.smtp_host)
    }
    .port(config.smtp_port);
    if let (Some(username), Some(password)) = (&config.username, &config.password) {
        transport = transport.credentials(Credentials::new(username.clone(), password.clone()));
    }
    transport
        .build()
        .send(&message)
        .map(|_| ())
        .map_err(|_| "smtp_send_failed".to_string())
}

async fn record_outcome(
    pool: &PgPool,
    event: &DueEvent,
    result: Result<(), String>,
) -> Result<(), sqlx::Error> {
    match result {
        Ok(()) => {
            sqlx::query(
                "UPDATE notification_events SET status = 'sent', sent_at = now(), last_error = NULL, updated_at = now() WHERE id = $1",
            )
            .bind(event.id)
            .execute(pool)
            .await?;
            if event.event_type == "channel.test"
                && let Some(channel_id) = event.channel_id
            {
                sqlx::query(
                    "UPDATE notification_channels SET last_test_status = 'sent' WHERE id = $1",
                )
                .bind(channel_id)
                .execute(pool)
                .await?;
            }
        }
        Err(message) => {
            let message: String = message.chars().take(MAX_ERROR_CHARS).collect();
            if event.attempts >= MAX_ATTEMPTS {
                sqlx::query(
                    "UPDATE notification_events SET status = 'failed', last_error = $2, updated_at = now() WHERE id = $1",
                )
                .bind(event.id)
                .bind(&message)
                .execute(pool)
                .await?;
                if event.event_type == "channel.test"
                    && let Some(channel_id) = event.channel_id
                {
                    sqlx::query(
                        "UPDATE notification_channels SET last_test_status = 'failed' WHERE id = $1",
                    )
                    .bind(channel_id)
                    .execute(pool)
                    .await?;
                }
            } else {
                let delay = retry_delay_seconds(event.attempts);
                sqlx::query(
                    "UPDATE notification_events SET status = 'pending', last_error = $2, next_attempt_at = now() + make_interval(secs => $3), updated_at = now() WHERE id = $1",
                )
                .bind(event.id)
                .bind(message)
                .bind(delay as f64)
                .execute(pool)
                .await?;
            }
        }
    }
    Ok(())
}

fn retry_delay_seconds(attempts: i32) -> i64 {
    (1_i64 << attempts.clamp(1, 9) as u32).min(300)
}

pub async fn process_due(worker: &NotificationWorker, limit: usize) -> Result<usize, sqlx::Error> {
    let mut processed = 0;
    for _ in 0..limit {
        let Some(event) = claim_next(&worker.pool).await? else {
            break;
        };
        let result = deliver(&worker.pool, &worker.encryption_key, &event).await;
        record_outcome(&worker.pool, &event, result).await?;
        processed += 1;
    }
    Ok(processed)
}

#[cfg(test)]
mod tests {
    use super::{config_summary, retry_delay_seconds, validate_channel_config};
    use serde_json::json;

    #[test]
    fn retry_delay_is_exponential_and_bounded() {
        assert_eq!(retry_delay_seconds(1), 2);
        assert_eq!(retry_delay_seconds(2), 4);
        assert_eq!(retry_delay_seconds(8), 256);
        assert_eq!(retry_delay_seconds(9), 300);
    }

    #[test]
    fn webhook_validation_requires_https_except_loopback() {
        assert!(
            validate_channel_config(
                "webhook",
                &json!({"url": "https://hooks.example.test/listbridge"})
            )
            .is_ok()
        );
        assert!(
            validate_channel_config("webhook", &json!({"url": "http://127.0.0.1:9000/hook"}))
                .is_ok()
        );
        assert_eq!(
            validate_channel_config(
                "webhook",
                &json!({"url": "http://hooks.example.test/listbridge"})
            )
            .expect_err("http must be rejected"),
            "webhook_http_requires_localhost"
        );
        assert!(
            validate_channel_config(
                "webhook",
                &json!({"url": "https://user@hooks.example.test/hook"})
            )
            .is_err()
        );
        assert_eq!(
            validate_channel_config(
                "webhook",
                &json!({"url": "https://169.254.169.254/latest/meta-data"})
            )
            .expect_err("link-local metadata must be rejected"),
            "webhook_host_not_allowed"
        );
    }

    #[test]
    fn email_validation_checks_recipients_and_tls() {
        assert!(
            validate_channel_config(
                "email",
                &json!({
                    "smtp_host": "smtp.example.test",
                    "smtp_port": 587,
                    "tls": "starttls",
                    "from": "listbridge@example.test",
                    "to": ["ops@example.test"],
                })
            )
            .is_ok()
        );
        assert!(
            validate_channel_config(
                "email",
                &json!({
                    "smtp_host": "smtp.example.test",
                    "smtp_port": 587,
                    "tls": "none",
                    "from": "listbridge@example.test",
                    "to": [],
                })
            )
            .is_err()
        );
        assert_eq!(
            validate_channel_config(
                "email",
                &json!({
                    "smtp_host": "smtp.example.test",
                    "smtp_port": 25,
                    "tls": "none",
                    "from": "listbridge@example.test",
                    "to": ["ops@example.test"],
                    "username": "mailer",
                    "password": "cleartext-password",
                })
            )
            .expect_err("credentials require TLS"),
            "smtp_auth_requires_tls"
        );
        assert_eq!(
            validate_channel_config(
                "email",
                &json!({
                    "smtp_host": "169.254.169.254",
                    "smtp_port": 25,
                    "tls": "none",
                    "from": "listbridge@example.test",
                    "to": ["ops@example.test"],
                })
            )
            .expect_err("metadata SMTP host must be rejected"),
            "smtp_host_not_allowed"
        );
    }

    #[test]
    fn summaries_do_not_expose_webhook_paths_or_passwords() {
        let webhook = config_summary(
            "webhook",
            &json!({"url": "https://hooks.example.test/secret-token"}),
        );
        assert_eq!(webhook["host"], "hooks.example.test");
        assert!(!webhook.to_string().contains("secret-token"));

        let email = config_summary(
            "email",
            &json!({
                "smtp_host": "smtp.example.test",
                "smtp_port": 587,
                "tls": "starttls",
                "from": "listbridge@example.test",
                "to": ["ops@example.test"],
                "username": "mailer",
                "password": "super-secret",
            }),
        );
        assert_eq!(email["has_password"], true);
        assert!(!email.to_string().contains("super-secret"));
    }
}
