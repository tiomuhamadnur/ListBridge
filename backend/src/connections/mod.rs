use std::collections::BTreeSet;

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::{
    Json, Router,
    routing::{get, post, put},
};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::auth::{AppState, AuthUser, require_csrf, require_permission};
use crate::graph::{GraphClient, GraphConnector, RopcAuthProvider, RopcConfig};
use crate::repositories::{audit, connections as repo};
use crate::schema::identifier::qualified_table;
use crate::security::{decrypt_credential, encrypt_credential, validate_sharepoint_url};

#[derive(Deserialize)]
pub struct CreateConnectionRequest {
    pub name: String,
    pub site_url: String,
    pub list_id: String,
    pub username: Option<String>,
    pub password: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateConnectionRequest {
    pub name: String,
    pub username: Option<String>,
    pub password: Option<String>,
}

impl std::fmt::Debug for UpdateConnectionRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdateConnectionRequest")
            .field("name", &self.name)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

impl std::fmt::Debug for CreateConnectionRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreateConnectionRequest")
            .field("name", &self.name)
            .field("site_url", &self.site_url)
            .field("list_id", &self.list_id)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

#[derive(Serialize, Deserialize)]
struct StoredRopcCredential {
    kind: String,
    username: String,
    password: String,
}

impl std::fmt::Debug for StoredRopcCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredRopcCredential")
            .field("kind", &self.kind)
            .field("username", &self.username)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Deserialize)]
pub struct TestConnectionRequest {
    pub site_url: String,
    pub list_name: String,
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for TestConnectionRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TestConnectionRequest")
            .field("site_url", &self.site_url)
            .field("list_name", &self.list_name)
            .field("username", &self.username)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Deserialize)]
pub struct PreviewConnectionRequest {
    pub site_url: String,
    pub list_name: String,
    pub username: String,
    pub password: String,
    pub top: Option<u32>,
}

impl std::fmt::Debug for PreviewConnectionRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewConnectionRequest")
            .field("site_url", &self.site_url)
            .field("list_name", &self.list_name)
            .field("username", &self.username)
            .field("password", &"[REDACTED]")
            .field("top", &self.top)
            .finish()
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/connections",
            get(list_connections).post(create_connection),
        )
        .route("/api/connections/test", post(test_connection))
        .route("/api/connections/preview", post(preview_connection_sample))
        .route(
            "/api/connections/{id}",
            put(update_connection).delete(delete_connection),
        )
        .route("/api/connections/{id}/preview", get(preview_connection))
}

fn error(
    status: axum::http::StatusCode,
    code: &str,
    details: Option<serde_json::Value>,
) -> Response {
    let mut body = json!({"error": code});
    if let Some(details) = details {
        body["details"] = details;
        if let Some(message) = body["details"].get("message").and_then(|v| v.as_str()) {
            body["message"] = json!(message);
        }
    }
    (status, Json(body)).into_response()
}

fn is_unique_connection_name(err: &sqlx::Error) -> bool {
    err.as_database_error()
        .is_some_and(|error| error.is_unique_violation())
}

fn bad_request(code: &str) -> Response {
    error(axum::http::StatusCode::BAD_REQUEST, code, None)
}
fn not_found() -> Response {
    error(axum::http::StatusCode::NOT_FOUND, "not_found", None)
}
fn internal() -> Response {
    error(
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        None,
    )
}

async fn list_connections(State(state): State<AppState>, user: AuthUser) -> Response {
    if let Err(resp) = require_permission(&user, "connections.read") {
        return resp;
    }
    let mut conn = match state.pool.acquire().await {
        Ok(c) => c,
        Err(_) => return internal(),
    };
    match repo::list(&mut conn).await {
        Ok(items) => Json(items).into_response(),
        Err(_) => internal(),
    }
}

fn graph_defaults(state: &AppState) -> Result<(&str, &str), Response> {
    let tenant = state.graph_tenant_id.as_deref().ok_or_else(|| {
        error(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "graph_not_configured",
            Some(json!({"message":"LISTBRIDGE_GRAPH_TENANT_ID is required"})),
        )
    })?;
    let client = state.graph_client_id.as_deref().ok_or_else(|| {
        error(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "graph_not_configured",
            Some(json!({"message":"LISTBRIDGE_GRAPH_CLIENT_ID is required"})),
        )
    })?;
    Ok((tenant, client))
}

fn build_stored_credential(
    payload: &CreateConnectionRequest,
) -> Result<Option<StoredRopcCredential>, Response> {
    match (payload.username.as_deref(), payload.password.as_deref()) {
        (None, None) => Ok(None),
        (Some(username), Some(password)) => {
            let username = username.trim();
            let password = password.trim();
            if username.is_empty() || password.is_empty() {
                return Err(bad_request("invalid_credential"));
            }
            Ok(Some(StoredRopcCredential {
                kind: "ropc_v1".to_string(),
                username: username.to_string(),
                password: password.to_string(),
            }))
        }
        _ => Err(bad_request("username_and_password_required_together")),
    }
}

async fn create_connection(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Json(payload): Json<CreateConnectionRequest>,
) -> Response {
    if let Err(resp) = require_permission(&user, "connections.create") {
        return resp;
    }
    if let Err(resp) = require_csrf(&headers, &user) {
        return resp;
    }
    if payload.name.trim().is_empty() {
        return bad_request("invalid_name");
    }
    if let Err(msg) = validate_sharepoint_url(&payload.site_url) {
        return error(
            axum::http::StatusCode::BAD_REQUEST,
            "invalid_site_url",
            Some(json!({"message": msg})),
        );
    }
    if payload.list_id.trim().is_empty() {
        return bad_request("invalid_list_id");
    }
    let (default_tenant, default_client) = match graph_defaults(&state) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let stored = match build_stored_credential(&payload) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal(),
    };
    let new = repo::NewConnection {
        name: payload.name.trim(),
        site_url: payload.site_url.trim(),
        list_id: payload.list_id.trim(),
        tenant_id: Some(default_tenant),
        client_id: default_client,
    };
    let id = match stored {
        Some(cred) => {
            let secret = match serde_json::to_string(&cred) {
                Ok(v) => SecretString::from(v),
                Err(_) => return internal(),
            };
            let encrypted = match encrypt_credential(&secret, &state.encryption_key) {
                Ok(v) => v,
                Err(_) => return internal(),
            };
            match repo::create_with_credential(&mut tx, &new, &encrypted).await {
                Ok(id) => id,
                Err(err) if is_unique_connection_name(&err) => {
                    return error(
                        axum::http::StatusCode::CONFLICT,
                        "connection_name_taken",
                        Some(json!({"message": "connection name is already in use"})),
                    );
                }
                Err(_) => return internal(),
            }
        }
        None => match repo::create(&mut tx, &new).await {
            Ok(id) => id,
            Err(err) if is_unique_connection_name(&err) => {
                return error(
                    axum::http::StatusCode::CONFLICT,
                    "connection_name_taken",
                    Some(json!({"message": "connection name is already in use"})),
                );
            }
            Err(_) => return internal(),
        },
    };
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "connections.created",
        Some("connection"),
        Some(&id.to_string()),
        Some(&json!({"name": new.name, "has_credential": payload.username.is_some()})),
    )
    .await;
    match tx.commit().await {
        Ok(()) => (axum::http::StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
        Err(_) => internal(),
    }
}

async fn update_connection(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateConnectionRequest>,
) -> Response {
    if let Err(resp) = require_permission(&user, "connections.update") {
        return resp;
    }
    if let Err(resp) = require_csrf(&headers, &user) {
        return resp;
    }
    let name = payload.name.trim();
    if name.is_empty() {
        return bad_request("invalid_name");
    }

    let username = payload
        .username
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let password = payload
        .password
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let credentials_changed = username.is_some() || password.is_some();

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal(),
    };
    let locked: Option<Uuid> =
        match sqlx::query_scalar("SELECT id FROM sharepoint_connections WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
        {
            Ok(locked) => locked,
            Err(_) => return internal(),
        };
    if locked.is_none() {
        return not_found();
    }

    let stored_credential = if credentials_changed {
        let current = match repo::load_credential(&mut tx, id).await {
            Ok(Some(encrypted)) => {
                let secret = match decrypt_credential(&encrypted, &state.encryption_key) {
                    Ok(secret) => secret,
                    Err(_) => return internal(),
                };
                let current: StoredRopcCredential =
                    match serde_json::from_str(secret.expose_secret()) {
                        Ok(current) => current,
                        Err(_) => return internal(),
                    };
                if current.kind != "ropc_v1" {
                    return bad_request("unsupported_credential_kind");
                }
                Some(current)
            }
            Ok(None) => None,
            Err(_) => return internal(),
        };
        let updated = match (current, username, password) {
            (Some(current), username, password) => StoredRopcCredential {
                kind: "ropc_v1".to_string(),
                username: username.unwrap_or(current.username),
                password: password.unwrap_or(current.password),
            },
            (None, Some(username), Some(password)) => StoredRopcCredential {
                kind: "ropc_v1".to_string(),
                username,
                password,
            },
            (None, _, _) => return bad_request("username_and_password_required_together"),
        };
        if updated.username.trim().is_empty() || updated.password.is_empty() {
            return bad_request("invalid_credential");
        }
        let serialized = match serde_json::to_string(&updated) {
            Ok(value) => SecretString::from(value),
            Err(_) => return internal(),
        };
        match encrypt_credential(&serialized, &state.encryption_key) {
            Ok(encrypted) => Some(encrypted),
            Err(_) => return internal(),
        }
    } else {
        None
    };

    if let Err(db_error) = repo::update(&mut tx, id, name, stored_credential.as_ref()).await {
        if is_unique_connection_name(&db_error) {
            return error(
                axum::http::StatusCode::CONFLICT,
                "connection_name_taken",
                Some(json!({"message": "connection name is already in use"})),
            );
        }
        return internal();
    }
    if audit::append(
        &mut tx,
        Some(user.id),
        "connections.updated",
        Some("connection"),
        Some(&id.to_string()),
        Some(&json!({"name": name, "credential_changed": credentials_changed})),
    )
    .await
    .is_err()
    {
        return internal();
    }
    match tx.commit().await {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(_) => internal(),
    }
}

async fn delete_connection(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(resp) = require_permission(&user, "connections.delete") {
        return resp;
    }
    if let Err(resp) = require_csrf(&headers, &user) {
        return resp;
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal(),
    };
    let locked: Option<Uuid> =
        match sqlx::query_scalar("SELECT id FROM sharepoint_connections WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
        {
            Ok(locked) => locked,
            Err(_) => return internal(),
        };
    if locked.is_none() {
        return not_found();
    }
    let connection = match repo::get(&mut tx, id).await {
        Ok(Some(connection)) => connection,
        Ok(None) => return not_found(),
        Err(_) => return internal(),
    };
    let mappings: Vec<(String, String)> = match sqlx::query_as(
        "SELECT target_schema, target_table FROM schema_mappings WHERE connection_id = $1",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(mappings) => mappings,
        Err(_) => return internal(),
    };
    let mut targets = BTreeSet::new();
    for (schema, table) in mappings {
        let target = match qualified_table(&schema, &table) {
            Ok(target) => target,
            Err(_) => return bad_request("invalid_target_table"),
        };
        let used_elsewhere: bool = match sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM schema_mappings WHERE target_schema = $1 AND target_table = $2 AND connection_id <> $3)",
        )
        .bind(&schema)
        .bind(&table)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(used) => used,
            Err(_) => return internal(),
        };
        if used_elsewhere {
            return error(
                axum::http::StatusCode::CONFLICT,
                "target_table_in_use",
                Some(json!({"target_table": target})),
            );
        }
        targets.insert(target);
    }
    for target in &targets {
        if sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "DROP TABLE IF EXISTS {target}"
        )))
        .execute(&mut *tx)
        .await
        .is_err()
        {
            return error(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "delete_target_table_failed",
                Some(json!({"target_table": target})),
            );
        }
    }
    match sqlx::query("DELETE FROM sharepoint_connections WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
    {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return not_found(),
        Err(_) => return internal(),
    }
    let dropped_tables: Vec<&String> = targets.iter().collect();
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "connections.deleted",
        Some("connection"),
        Some(&id.to_string()),
        Some(&json!({
            "name": connection.name,
            "dropped_tables": dropped_tables,
        })),
    )
    .await;
    match tx.commit().await {
        Ok(()) => Json(json!({
            "ok": true,
            "deleted_connection_id": id,
            "dropped_tables": targets,
        }))
        .into_response(),
        Err(_) => internal(),
    }
}

async fn test_connection(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Json(payload): Json<TestConnectionRequest>,
) -> Response {
    if let Err(resp) = require_permission(&user, "connections.test") {
        return resp;
    }
    if let Err(resp) = require_csrf(&headers, &user) {
        return resp;
    }
    if let Err(msg) = validate_sharepoint_url(&payload.site_url) {
        return error(
            axum::http::StatusCode::BAD_REQUEST,
            "invalid_site_url",
            Some(json!({"message": msg})),
        );
    }
    let (tenant_id, client_id) = match graph_defaults(&state) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let mut cfg = RopcConfig::new(
        tenant_id,
        client_id,
        payload.username.trim(),
        SecretString::from(payload.password),
    );
    cfg.authority_base = state.graph_authority.clone();
    let provider = match RopcAuthProvider::new(cfg) {
        Ok(p) => p,
        Err(e) => return graph_error(e),
    };
    let client = match GraphClient::with_base_url(provider, state.graph_base_url.clone()) {
        Ok(c) => c,
        Err(e) => return graph_error(e),
    };
    if let Err(e) = client.ensure_token().await {
        return graph_error(e);
    }
    let site = match client.resolve_site(&payload.site_url).await {
        Ok(v) => v,
        Err(e) => return graph_error(e),
    };
    let list = match client.resolve_list(&site.id, &payload.list_name).await {
        Ok(v) => v,
        Err(e) => return graph_error(e),
    };
    let columns = match client.list_columns(&site.id, &list.id).await {
        Ok(v) => v,
        Err(e) => return graph_error(e),
    };
    Json(json!({
        "ok": true,
        "provider": "ropc",
        "site": site,
        "list": list,
        "column_count": columns.len(),
        "warning": "ROPC is optional and tenant-specific. MFA/Conditional Access accounts are unsupported by this provider; do not bypass tenant policy."
    })).into_response()
}

async fn preview_connection_sample(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Json(payload): Json<PreviewConnectionRequest>,
) -> Response {
    if let Err(resp) = require_permission(&user, "connections.test") {
        return resp;
    }
    if let Err(resp) = require_csrf(&headers, &user) {
        return resp;
    }
    if let Err(msg) = validate_sharepoint_url(&payload.site_url) {
        return error(
            axum::http::StatusCode::BAD_REQUEST,
            "invalid_site_url",
            Some(json!({"message": msg})),
        );
    }
    let (tenant_id, client_id) = match graph_defaults(&state) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let mut cfg = RopcConfig::new(
        tenant_id,
        client_id,
        payload.username.trim(),
        SecretString::from(payload.password),
    );
    cfg.authority_base = state.graph_authority.clone();
    let provider = match RopcAuthProvider::new(cfg) {
        Ok(p) => p,
        Err(e) => return graph_error(e),
    };
    let client = match GraphClient::with_base_url(provider, state.graph_base_url.clone()) {
        Ok(c) => c,
        Err(e) => return graph_error(e),
    };
    if let Err(e) = client.ensure_token().await {
        return graph_error(e);
    }
    let site = match client.resolve_site(&payload.site_url).await {
        Ok(v) => v,
        Err(e) => return graph_error(e),
    };
    let list = match client.resolve_list(&site.id, &payload.list_name).await {
        Ok(v) => v,
        Err(e) => return graph_error(e),
    };
    let columns = match client.list_columns(&site.id, &list.id).await {
        Ok(v) => v,
        Err(e) => return graph_error(e),
    };
    let top = payload.top.unwrap_or(10).clamp(1, 25);
    let page = match client.list_items_page(&site.id, &list.id, None, top).await {
        Ok(v) => v,
        Err(e) => return graph_error(e),
    };
    Json(json!({
        "ok": true,
        "provider": "ropc",
        "site": site,
        "list": list,
        "columns": columns,
        "items": page.items,
        "next_link_present": page.next_link.is_some(),
        "warning": "ROPC is optional and tenant-specific. MFA/Conditional Access accounts are unsupported by this provider; do not bypass tenant policy."
    }))
    .into_response()
}

async fn preview_connection(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(resp) = require_permission(&user, "connections.test") {
        return resp;
    }
    let mut conn = match state.pool.acquire().await {
        Ok(c) => c,
        Err(_) => return internal(),
    };
    let Some(connection) = (match repo::get(&mut conn, id).await {
        Ok(v) => v,
        Err(_) => return internal(),
    }) else {
        return not_found();
    };
    let Some(enc) = (match repo::load_credential(&mut conn, id).await {
        Ok(v) => v,
        Err(_) => return internal(),
    }) else {
        return bad_request("connection_has_no_credential");
    };
    let secret = match decrypt_credential(&enc, &state.encryption_key) {
        Ok(v) => v,
        Err(_) => return internal(),
    };
    let stored: StoredRopcCredential = match serde_json::from_str(secret.expose_secret()) {
        Ok(v) => v,
        Err(_) => {
            return error(
                axum::http::StatusCode::BAD_REQUEST,
                "unsupported_credential_shape",
                None,
            );
        }
    };
    if stored.kind != "ropc_v1" {
        return error(
            axum::http::StatusCode::BAD_REQUEST,
            "unsupported_credential_kind",
            None,
        );
    }

    let (tenant_id, client_id) = match graph_defaults(&state) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let mut cfg = RopcConfig::new(
        tenant_id,
        client_id,
        stored.username,
        SecretString::from(stored.password),
    );
    cfg.authority_base = state.graph_authority.clone();
    let provider = match RopcAuthProvider::new(cfg) {
        Ok(p) => p,
        Err(e) => return graph_error(e),
    };
    let client = match GraphClient::with_base_url(provider, state.graph_base_url.clone()) {
        Ok(c) => c,
        Err(e) => return graph_error(e),
    };
    if let Err(e) = client.ensure_token().await {
        return graph_error(e);
    }
    let site = match client.resolve_site(&connection.site_url).await {
        Ok(v) => v,
        Err(e) => return graph_error(e),
    };
    let list = match client.resolve_list(&site.id, &connection.list_id).await {
        Ok(v) => v,
        Err(e) => return graph_error(e),
    };
    let columns = match client.list_columns(&site.id, &list.id).await {
        Ok(v) => v,
        Err(e) => return graph_error(e),
    };
    let page = match client.list_items_page(&site.id, &list.id, None, 10).await {
        Ok(v) => v,
        Err(e) => return graph_error(e),
    };
    Json(json!({
        "ok": true,
        "provider": "ropc",
        "site": site,
        "list": list,
        "columns": columns,
        "items": page.items,
        "next_link_present": page.next_link.is_some(),
        "warning": "ROPC is optional and tenant-specific. MFA/Conditional Access accounts are unsupported by this provider; do not bypass tenant policy."
    }))
    .into_response()
}

pub async fn graph_client_for_connection(
    state: &AppState,
    encrypted: &crate::security::EncryptedCredential,
) -> Result<GraphClient<RopcAuthProvider>, Response> {
    let (tenant_id, client_id) = match graph_defaults(state) {
        Ok(v) => v,
        Err(resp) => return Err(resp),
    };
    let secret = match decrypt_credential(encrypted, &state.encryption_key) {
        Ok(v) => v,
        Err(_) => return Err(internal()),
    };
    let stored: StoredRopcCredential = match serde_json::from_str(secret.expose_secret()) {
        Ok(v) => v,
        Err(_) => {
            return Err(error(
                axum::http::StatusCode::BAD_REQUEST,
                "unsupported_credential_shape",
                None,
            ));
        }
    };
    if stored.kind != "ropc_v1" {
        return Err(error(
            axum::http::StatusCode::BAD_REQUEST,
            "unsupported_credential_kind",
            None,
        ));
    }
    let mut cfg = RopcConfig::new(
        tenant_id,
        client_id,
        stored.username,
        SecretString::from(stored.password),
    );
    cfg.authority_base = state.graph_authority.clone();
    let provider = RopcAuthProvider::new(cfg).map_err(graph_error)?;
    let client =
        GraphClient::with_base_url(provider, state.graph_base_url.clone()).map_err(graph_error)?;
    client.ensure_token().await.map_err(graph_error)?;
    Ok(client)
}

pub fn graph_error(err: crate::graph::AuthError) -> Response {
    let status = match err.kind {
        crate::graph::AuthErrorKind::InvalidCredentials => axum::http::StatusCode::UNAUTHORIZED,
        crate::graph::AuthErrorKind::MfaRequired
        | crate::graph::AuthErrorKind::ConditionalAccessBlocked => {
            axum::http::StatusCode::FORBIDDEN
        }
        crate::graph::AuthErrorKind::ConsentRequired
        | crate::graph::AuthErrorKind::PermissionDenied => axum::http::StatusCode::FORBIDDEN,
        crate::graph::AuthErrorKind::Throttling => axum::http::StatusCode::TOO_MANY_REQUESTS,
        crate::graph::AuthErrorKind::Unsupported | crate::graph::AuthErrorKind::InvalidResponse => {
            axum::http::StatusCode::BAD_REQUEST
        }
        crate::graph::AuthErrorKind::Network
        | crate::graph::AuthErrorKind::Tls
        | crate::graph::AuthErrorKind::Unknown => axum::http::StatusCode::BAD_GATEWAY,
    };
    error(
        status,
        "graph_error",
        Some(json!({
            "kind": err.kind,
            "status": err.status,
            "code": err.code,
            "message": err.message,
            "retry_after_seconds": err.retry_after_seconds,
            "actionable": err.is_actionable_block(),
        })),
    )
}

pub fn graph_error_sync(
    err: &crate::graph::AuthError,
) -> (&'static str, String, axum::http::StatusCode, Option<u64>) {
    use crate::graph::AuthErrorKind as Kind;
    let (code, status) = match &err.kind {
        Kind::InvalidCredentials => (
            "graph_invalid_credentials",
            axum::http::StatusCode::UNAUTHORIZED,
        ),
        Kind::MfaRequired => ("graph_mfa_required", axum::http::StatusCode::FORBIDDEN),
        Kind::ConditionalAccessBlocked => (
            "graph_conditional_access_blocked",
            axum::http::StatusCode::FORBIDDEN,
        ),
        Kind::ConsentRequired => ("graph_consent_required", axum::http::StatusCode::FORBIDDEN),
        Kind::PermissionDenied => ("graph_permission_denied", axum::http::StatusCode::FORBIDDEN),
        Kind::Throttling => (
            "graph_throttling",
            axum::http::StatusCode::TOO_MANY_REQUESTS,
        ),
        Kind::Unsupported => ("graph_unsupported", axum::http::StatusCode::BAD_REQUEST),
        Kind::InvalidResponse => (
            "graph_invalid_response",
            axum::http::StatusCode::BAD_GATEWAY,
        ),
        Kind::Network | Kind::Tls | Kind::Unknown => {
            ("graph_error", axum::http::StatusCode::BAD_GATEWAY)
        }
    };
    (code, err.message.clone(), status, err.retry_after_seconds)
}

#[cfg(test)]
mod tests {
    use super::{
        CreateConnectionRequest, PreviewConnectionRequest, StoredRopcCredential,
        TestConnectionRequest, build_stored_credential,
    };

    const SECRET: &str = "SuperSecretPassword!9x";

    #[test]
    fn stored_credential_debug_redacts_password() {
        let cred = StoredRopcCredential {
            kind: "ropc_v1".into(),
            username: "user@example.test".into(),
            password: SECRET.into(),
        };
        let rendered = format!("{cred:?}");
        assert!(!rendered.contains(SECRET));
        assert!(rendered.contains("[REDACTED]"));
    }

    #[test]
    fn request_debug_redacts_password() {
        let create = CreateConnectionRequest {
            name: "conn".into(),
            site_url: "https://contoso.sharepoint.com/sites/Ops".into(),
            list_id: "list1".into(),
            username: Some("user@example.test".into()),
            password: Some(SECRET.into()),
        };
        let test = TestConnectionRequest {
            site_url: "https://contoso.sharepoint.com/sites/Ops".into(),
            list_name: "Items".into(),
            username: "user@example.test".into(),
            password: SECRET.into(),
        };
        let preview = PreviewConnectionRequest {
            site_url: "https://contoso.sharepoint.com/sites/Ops".into(),
            list_name: "Items".into(),
            username: "user@example.test".into(),
            password: SECRET.into(),
            top: Some(10),
        };
        for rendered in [
            format!("{create:?}"),
            format!("{test:?}"),
            format!("{preview:?}"),
        ] {
            assert!(!rendered.contains(SECRET));
            assert!(rendered.contains("[REDACTED]"));
        }
    }

    #[test]
    fn build_stored_credential_rejects_partial_credentials() {
        let partial = CreateConnectionRequest {
            name: "conn".into(),
            site_url: "https://contoso.sharepoint.com/sites/Ops".into(),
            list_id: "list1".into(),
            username: Some("user@example.test".into()),
            password: None,
        };
        assert!(build_stored_credential(&partial).is_err());

        let both = CreateConnectionRequest {
            password: Some(SECRET.into()),
            ..partial
        };
        let stored = build_stored_credential(&both)
            .expect("valid")
            .expect("credential");
        assert_eq!(stored.kind, "ropc_v1");
        assert_eq!(stored.username, "user@example.test");
        assert_eq!(stored.password, SECRET);
    }
}
