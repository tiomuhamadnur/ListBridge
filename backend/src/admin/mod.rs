use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::delete, routing::get, routing::patch};
use secrecy::SecretString;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::auth::{AppState, AuthUser, has_permission, require_csrf, require_permission};
use crate::repositories::{audit, rbac, users};
use crate::security::{hash_password, validate_password};

#[derive(Debug, Deserialize)]
pub struct CreateUserRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateUserRequest {
    pub is_active: bool,
}

#[derive(Debug, Deserialize)]
pub struct AssignRoleRequest {
    pub role_id: Uuid,
}

#[derive(Debug, Deserialize)]
pub struct CreateRoleRequest {
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateRolePermissionsRequest {
    pub permissions: Vec<String>,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/users", get(list_users).post(create_user))
        .route("/api/admin/users/{id}", patch(update_user))
        .route(
            "/api/admin/users/{id}/roles",
            get(get_user_roles).post(assign_role),
        )
        .route("/api/admin/users/{id}/roles/{role_id}", delete(remove_role))
        .route("/api/admin/roles", get(list_roles).post(create_role))
        .route("/api/admin/permissions", get(list_permissions))
        .route(
            "/api/admin/roles/{id}/permissions",
            get(get_role_permissions).put(update_role_permissions),
        )
}

fn error(status: axum::http::StatusCode, code: &str) -> Response {
    (status, Json(json!({"error":code}))).into_response()
}

fn bad_request(code: &str) -> Response {
    error(axum::http::StatusCode::BAD_REQUEST, code)
}

fn conflict(code: &str) -> Response {
    error(axum::http::StatusCode::CONFLICT, code)
}

fn not_found() -> Response {
    error(axum::http::StatusCode::NOT_FOUND, "not_found")
}

fn internal() -> Response {
    error(axum::http::StatusCode::INTERNAL_SERVER_ERROR, "internal")
}

async fn lock_superadmin_guard(conn: &mut sqlx::PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('listbridge.rbac_admin')::bigint)")
        .execute(&mut *conn)
        .await?;
    Ok(())
}

fn normalize_email(email: &str) -> Option<String> {
    let email = email.trim().to_ascii_lowercase();
    if email.len() < 5 || !email.contains('@') || email.starts_with('@') || email.ends_with('@') {
        return None;
    }
    Some(email)
}

fn valid_role_name(name: &str) -> bool {
    let name = name.trim();
    if name.len() < 3 || name.len() > 50 {
        return false;
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

async fn guard_write(
    user: &AuthUser,
    headers: &HeaderMap,
    permission: &str,
) -> Result<(), Response> {
    require_permission(user, permission)?;
    require_csrf(headers, user)
}

async fn list_users(State(state): State<AppState>, user: AuthUser) -> Response {
    if let Err(resp) = require_permission(&user, "users.manage") {
        return resp;
    }
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => return internal(),
    };
    match users::list_users(&mut conn).await {
        Ok(records) => Json(records).into_response(),
        Err(_) => internal(),
    }
}

async fn create_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Json(payload): Json<CreateUserRequest>,
) -> Response {
    if let Err(resp) = guard_write(&user, &headers, "users.manage").await {
        return resp;
    }
    let Some(email) = normalize_email(&payload.email) else {
        return bad_request("invalid_email");
    };
    let password = SecretString::from(payload.password);
    if validate_password(&password).is_err() {
        return bad_request("weak_password");
    }
    let password_hash = match hash_password(&password) {
        Ok(hash) => hash,
        Err(_) => return internal(),
    };

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal(),
    };
    if users::find_user_by_email(&mut tx, &email)
        .await
        .map(|found| found.is_some())
        .unwrap_or(true)
    {
        return conflict("email_exists");
    }
    let user_id = match users::insert_user(&mut tx, &email, &password_hash).await {
        Ok(id) => id,
        Err(_) => return internal(),
    };
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "users.created",
        Some("user"),
        Some(&user_id.to_string()),
        Some(&json!({"email":email})),
    )
    .await;
    match tx.commit().await {
        Ok(()) => (axum::http::StatusCode::CREATED, Json(json!({"id":user_id}))).into_response(),
        Err(_) => internal(),
    }
}

async fn update_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(user_id): Path<Uuid>,
    user: AuthUser,
    Json(payload): Json<UpdateUserRequest>,
) -> Response {
    if let Err(resp) = guard_write(&user, &headers, "users.manage").await {
        return resp;
    }
    if !payload.is_active && user_id == user.id {
        return bad_request("cannot_deactivate_self");
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal(),
    };
    if lock_superadmin_guard(&mut tx).await.is_err() {
        return internal();
    }
    if !payload.is_active {
        let is_superadmin = match rbac::user_is_superadmin(&mut tx, user_id).await {
            Ok(value) => value,
            Err(_) => return internal(),
        };
        if is_superadmin {
            let active = match users::count_active_superadmins(&mut tx).await {
                Ok(value) => value,
                Err(_) => return internal(),
            };
            if active <= 1 {
                return conflict("last_superadmin");
            }
        }
    }
    match users::set_active(&mut tx, user_id, payload.is_active).await {
        Ok(true) => {}
        Ok(false) => return not_found(),
        Err(_) => return internal(),
    }
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "users.updated",
        Some("user"),
        Some(&user_id.to_string()),
        Some(&json!({"is_active":payload.is_active})),
    )
    .await;
    match tx.commit().await {
        Ok(()) => Json(json!({"ok":true})).into_response(),
        Err(_) => internal(),
    }
}

async fn assign_role(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(user_id): Path<Uuid>,
    user: AuthUser,
    Json(payload): Json<AssignRoleRequest>,
) -> Response {
    if let Err(resp) = guard_write(&user, &headers, "users.manage").await {
        return resp;
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal(),
    };
    if users::find_by_id(&mut tx, user_id)
        .await
        .unwrap_or(None)
        .is_none()
    {
        return not_found();
    }
    let role = match rbac::find_role_by_id(&mut tx, payload.role_id).await {
        Ok(Some(role)) => role,
        Ok(None) => return not_found(),
        Err(_) => return internal(),
    };
    match users::assign_role(&mut tx, user_id, payload.role_id).await {
        Ok(()) => {}
        Err(_) => return internal(),
    }
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "users.role_assigned",
        Some("user"),
        Some(&user_id.to_string()),
        Some(&json!({"role":role.name})),
    )
    .await;
    match tx.commit().await {
        Ok(()) => Json(json!({"ok":true})).into_response(),
        Err(_) => internal(),
    }
}

async fn get_user_roles(
    State(state): State<AppState>,
    user: AuthUser,
    Path(user_id): Path<Uuid>,
) -> Response {
    if let Err(resp) = require_permission(&user, "users.manage") {
        return resp;
    }
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => return internal(),
    };
    match users::user_role_ids(&mut conn, user_id).await {
        Ok(role_ids) => Json(json!({"role_ids":role_ids})).into_response(),
        Err(_) => internal(),
    }
}

async fn remove_role(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((user_id, role_id)): Path<(Uuid, Uuid)>,
    user: AuthUser,
) -> Response {
    if let Err(resp) = guard_write(&user, &headers, "users.manage").await {
        return resp;
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal(),
    };
    if lock_superadmin_guard(&mut tx).await.is_err() {
        return internal();
    }
    let role = match rbac::find_role_by_id(&mut tx, role_id).await {
        Ok(Some(role)) => role,
        Ok(None) => return not_found(),
        Err(_) => return internal(),
    };
    if role.name == "superadmin" {
        if user_id == user.id {
            return bad_request("cannot_change_own_superadmin_role");
        }
        let active = match users::count_active_superadmins(&mut tx).await {
            Ok(value) => value,
            Err(_) => return internal(),
        };
        if active <= 1 {
            return conflict("last_superadmin");
        }
    }
    match users::remove_role(&mut tx, user_id, role_id).await {
        Ok(true) => {}
        Ok(false) => return not_found(),
        Err(_) => return internal(),
    }
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "users.role_removed",
        Some("user"),
        Some(&user_id.to_string()),
        Some(&json!({"role":role.name})),
    )
    .await;
    match tx.commit().await {
        Ok(()) => Json(json!({"ok":true})).into_response(),
        Err(_) => internal(),
    }
}

async fn list_roles(State(state): State<AppState>, user: AuthUser) -> Response {
    if !has_permission(&user, "roles.manage") && !has_permission(&user, "users.manage") {
        return error(axum::http::StatusCode::FORBIDDEN, "forbidden");
    }
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => return internal(),
    };
    match rbac::list_roles(&mut conn).await {
        Ok(records) => Json(records).into_response(),
        Err(_) => internal(),
    }
}

async fn create_role(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Json(payload): Json<CreateRoleRequest>,
) -> Response {
    if let Err(resp) = guard_write(&user, &headers, "roles.manage").await {
        return resp;
    }
    let name = payload.name.trim().to_ascii_lowercase();
    if !valid_role_name(&name) || rbac::PERMISSIONS.iter().any(|(code, _)| *code == name) {
        return bad_request("invalid_role_name");
    }
    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal(),
    };
    if rbac::role_id_by_name(&mut tx, &name)
        .await
        .map(|found| found.is_some())
        .unwrap_or(true)
    {
        return conflict("role_exists");
    }
    let role_id = match rbac::insert_role(&mut tx, &name, description).await {
        Ok(id) => id,
        Err(_) => return internal(),
    };
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "roles.created",
        Some("role"),
        Some(&role_id.to_string()),
        Some(&json!({"name":name})),
    )
    .await;
    match tx.commit().await {
        Ok(()) => (axum::http::StatusCode::CREATED, Json(json!({"id":role_id}))).into_response(),
        Err(_) => internal(),
    }
}

async fn list_permissions(State(state): State<AppState>, user: AuthUser) -> Response {
    if let Err(resp) = require_permission(&user, "roles.manage") {
        return resp;
    }
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => return internal(),
    };
    match rbac::list_permissions(&mut conn).await {
        Ok(records) => Json(records).into_response(),
        Err(_) => internal(),
    }
}

async fn get_role_permissions(
    State(state): State<AppState>,
    user: AuthUser,
    Path(role_id): Path<Uuid>,
) -> Response {
    if let Err(resp) = require_permission(&user, "roles.manage") {
        return resp;
    }
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => return internal(),
    };
    match rbac::role_permission_codes(&mut conn, role_id).await {
        Ok(permissions) => Json(json!({"permissions":permissions})).into_response(),
        Err(_) => internal(),
    }
}

async fn update_role_permissions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(role_id): Path<Uuid>,
    user: AuthUser,
    Json(payload): Json<UpdateRolePermissionsRequest>,
) -> Response {
    if let Err(resp) = guard_write(&user, &headers, "roles.manage").await {
        return resp;
    }
    let mut permissions = payload.permissions;
    permissions.sort();
    permissions.dedup();
    if permissions
        .iter()
        .any(|code| !rbac::PERMISSIONS.iter().any(|(known, _)| known == code))
    {
        return bad_request("unknown_permission");
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal(),
    };
    let role = match rbac::find_role_by_id(&mut tx, role_id).await {
        Ok(Some(role)) => role,
        Ok(None) => return not_found(),
        Err(_) => return internal(),
    };
    if role.is_system || role.name == "superadmin" {
        return conflict("system_role_immutable");
    }
    match rbac::replace_role_permissions(&mut tx, role_id, &permissions).await {
        Ok(()) => {}
        Err(_) => return internal(),
    }
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "roles.permissions_updated",
        Some("role"),
        Some(&role_id.to_string()),
        Some(&json!({"name":role.name,"permissions":permissions})),
    )
    .await;
    match tx.commit().await {
        Ok(()) => Json(json!({"ok":true})).into_response(),
        Err(_) => internal(),
    }
}
