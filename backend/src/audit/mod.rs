use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::get};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::auth::{AppState, AuthUser, require_permission};

const DEFAULT_LIMIT: i64 = 50;
const MAX_LIMIT: i64 = 200;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/audit/logs", get(list_logs))
        .route("/api/audit/logs/{kind}/{id}", get(get_log_detail))
}

fn error(status: StatusCode, code: &'static str, message: impl Into<String>) -> Response {
    (
        status,
        Json(json!({"error": code, "message": message.into()})),
    )
        .into_response()
}

#[derive(Debug, Clone, FromRow, Serialize)]
struct LogRow {
    kind: String,
    id: Uuid,
    created_at: DateTime<Utc>,
    scope: String,
    level: String,
    source: Option<String>,
    action: Option<String>,
    actor: Option<String>,
    target_type: Option<String>,
    target_id: Option<String>,
    correlation_id: Option<Uuid>,
    component: Option<String>,
    message: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct LogQuery {
    scope: Option<String>,
    source: Option<String>,
    action: Option<String>,
    level: Option<String>,
    actor: Option<String>,
    target_type: Option<String>,
    target_id: Option<String>,
    correlation_id: Option<String>,
    from: Option<String>,
    to: Option<String>,
    q: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn parse_datetime(value: &str, field: &str) -> Result<DateTime<Utc>, Response> {
    DateTime::parse_from_rfc3339(value)
        .map(|value| value.with_timezone(&Utc))
        .map_err(|_| {
            error(
                StatusCode::BAD_REQUEST,
                "invalid_filter",
                format!("{field} must be an RFC3339 timestamp"),
            )
        })
}

fn parse_cursor(value: &str) -> Result<(DateTime<Utc>, Uuid), Response> {
    let (timestamp, id) = value.split_once('|').ok_or_else(|| {
        error(
            StatusCode::BAD_REQUEST,
            "invalid_cursor",
            "cursor is invalid",
        )
    })?;
    let timestamp = DateTime::parse_from_rfc3339(timestamp)
        .map(|value| value.with_timezone(&Utc))
        .map_err(|_| {
            error(
                StatusCode::BAD_REQUEST,
                "invalid_cursor",
                "cursor timestamp is invalid",
            )
        })?;
    let id = Uuid::parse_str(id).map_err(|_| {
        error(
            StatusCode::BAD_REQUEST,
            "invalid_cursor",
            "cursor id is invalid",
        )
    })?;
    Ok((timestamp, id))
}

fn audit_scope(action: &str, actor_type: &str) -> &'static str {
    if action.starts_with("auth.") || actor_type == "anonymous" {
        "security"
    } else if actor_type == "worker" {
        "system"
    } else {
        "user"
    }
}

fn audit_level(action: &str) -> &'static str {
    if action.ends_with(".failed")
        || action.contains("rate_limited")
        || action.ends_with("run_failed")
    {
        "error"
    } else if action == "auth.login_failed" {
        "warn"
    } else {
        "info"
    }
}

async fn list_logs(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<LogQuery>,
) -> Response {
    if let Err(response) = require_permission(&user, "audit.read") {
        return response;
    }
    let scope = non_empty(query.scope).unwrap_or_else(|| "all".to_string());
    if !matches!(scope.as_str(), "all" | "user" | "system" | "security") {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_filter",
            "scope is invalid",
        );
    }
    let source = non_empty(query.source).unwrap_or_else(|| "all".to_string());
    if !matches!(source.as_str(), "all" | "audit" | "technical") {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_filter",
            "source is invalid",
        );
    }
    let level = non_empty(query.level).map(|value| value.to_ascii_lowercase());
    if let Some(level) = level.as_deref()
        && !matches!(level, "trace" | "debug" | "info" | "warn" | "error")
    {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_filter",
            "level is invalid",
        );
    }
    let correlation_id = match non_empty(query.correlation_id) {
        Some(value) => match Uuid::parse_str(&value) {
            Ok(id) => Some(id),
            Err(_) => {
                return error(
                    StatusCode::BAD_REQUEST,
                    "invalid_filter",
                    "correlation_id must be a UUID",
                );
            }
        },
        None => None,
    };
    let from = match non_empty(query.from) {
        Some(value) => match parse_datetime(&value, "from") {
            Ok(value) => Some(value),
            Err(response) => return response,
        },
        None => None,
    };
    let to = match non_empty(query.to) {
        Some(value) => match parse_datetime(&value, "to") {
            Ok(value) => Some(value),
            Err(response) => return response,
        },
        None => None,
    };
    let cursor = match non_empty(query.cursor) {
        Some(value) => match parse_cursor(&value) {
            Ok(value) => Some(value),
            Err(response) => return response,
        },
        None => None,
    };
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

    let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
        r#"
        WITH combined AS (
            SELECT
                'audit'::text AS kind,
                a.id,
                a.created_at,
                CASE
                    WHEN a.action LIKE 'auth.%' OR a.actor_type = 'anonymous' THEN 'security'
                    WHEN a.actor_type = 'worker' THEN 'system'
                    ELSE 'user'
                END AS scope,
                CASE
                    WHEN a.action LIKE '%.failed' OR a.action LIKE '%rate_limited%' OR a.action LIKE '%run_failed%' THEN 'error'
                    WHEN a.action = 'auth.login_failed' THEN 'warn'
                    ELSE 'info'
                END AS level,
                NULL::text AS source,
                a.action AS action,
                COALESCE(
                    a.actor_label,
                    CASE
                        WHEN a.actor_type = 'worker' THEN 'worker'
                        WHEN a.actor_type = 'anonymous' THEN 'anonymous'
                        WHEN a.target_type = 'user_email' THEN a.target_id
                        ELSE NULL
                    END
                ) AS actor,
                a.target_type,
                a.target_id,
                a.correlation_id,
                NULL::text AS component,
                NULL::text AS message,
                (
                    COALESCE(a.action, '') || ' ' ||
                    COALESCE(a.actor_label, '') || ' ' ||
                    COALESCE(a.target_type, '') || ' ' ||
                    COALESCE(a.target_id, '') || ' ' ||
                    COALESCE(a.details::text, '')
                ) AS search_text
            FROM audit_logs a
            UNION ALL
            SELECT
                'technical'::text AS kind,
                s.id,
                s.created_at,
                'system'::text AS scope,
                s.level,
                s.source,
                NULL::text AS action,
                NULL::text AS actor,
                NULL::text AS target_type,
                NULL::text AS target_id,
                NULL::uuid AS correlation_id,
                s.component,
                s.message,
                (s.component || ' ' || s.message || ' ' || s.fields::text) AS search_text
            FROM system_logs s
        )
        SELECT kind, id, created_at, scope, level, source, action, actor,
               target_type, target_id, correlation_id, component, message
        FROM combined
        WHERE TRUE
        "#,
    );
    if scope != "all" {
        builder.push(" AND scope = ").push_bind(scope);
    }
    if source == "audit" || source == "technical" {
        builder.push(" AND kind = ").push_bind(source);
    }
    if let Some(action) = non_empty(query.action) {
        builder
            .push(" AND action ILIKE ")
            .push_bind(format!("%{action}%"));
    }
    if let Some(level) = level {
        builder.push(" AND level = ").push_bind(level);
    }
    if let Some(actor) = non_empty(query.actor) {
        builder
            .push(" AND actor ILIKE ")
            .push_bind(format!("%{actor}%"));
    }
    if let Some(target_type) = non_empty(query.target_type) {
        builder.push(" AND target_type = ").push_bind(target_type);
    }
    if let Some(target_id) = non_empty(query.target_id) {
        builder.push(" AND target_id = ").push_bind(target_id);
    }
    if let Some(correlation_id) = correlation_id {
        builder
            .push(" AND correlation_id = ")
            .push_bind(correlation_id);
    }
    if let Some(from) = from {
        builder.push(" AND created_at >= ").push_bind(from);
    }
    if let Some(to) = to {
        builder.push(" AND created_at <= ").push_bind(to);
    }
    if let Some(search) = non_empty(query.q) {
        builder
            .push(" AND search_text ILIKE ")
            .push_bind(format!("%{search}%"));
    }
    if let Some((cursor_time, cursor_id)) = cursor {
        builder
            .push(" AND (created_at, id) < (")
            .push_bind(cursor_time)
            .push(", ")
            .push_bind(cursor_id)
            .push(")");
    }
    builder
        .push(" ORDER BY created_at DESC, id DESC LIMIT ")
        .push_bind(limit + 1);

    let mut rows: Vec<LogRow> = match builder.build_query_as().fetch_all(&state.pool).await {
        Ok(rows) => rows,
        Err(_) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "audit_query_failed",
                "failed to load audit logs",
            );
        }
    };
    let has_more = rows.len() as i64 > limit;
    if has_more {
        rows.truncate(limit as usize);
    }
    let next_cursor = if has_more {
        rows.last()
            .map(|row| format!("{}|{}", row.created_at.to_rfc3339(), row.id))
    } else {
        None
    };
    Json(json!({"items": rows, "next_cursor": next_cursor})).into_response()
}

async fn get_log_detail(
    State(state): State<AppState>,
    user: AuthUser,
    Path((kind, id)): Path<(String, Uuid)>,
) -> Response {
    if let Err(response) = require_permission(&user, "audit.read") {
        return response;
    }
    match kind.as_str() {
        "audit" => {
            #[derive(FromRow)]
            struct AuditDetail {
                id: Uuid,
                created_at: DateTime<Utc>,
                action: String,
                actor_type: String,
                actor_label: Option<String>,
                actor_user_id: Option<Uuid>,
                target_type: Option<String>,
                target_id: Option<String>,
                correlation_id: Uuid,
                details: Option<Value>,
            }
            let row: Option<AuditDetail> = match sqlx::query_as(
                r#"
                SELECT id, created_at, action, actor_type, actor_label, actor_user_id,
                       target_type, target_id, correlation_id, details
                FROM audit_logs WHERE id = $1
                "#,
            )
            .bind(id)
            .fetch_optional(&state.pool)
            .await
            {
                Ok(row) => row,
                Err(_) => {
                    return error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "audit_query_failed",
                        "failed to load audit log",
                    );
                }
            };
            let Some(row) = row else {
                return error(StatusCode::NOT_FOUND, "not_found", "audit log not found");
            };
            let actor = row.actor_label.clone().or_else(|| {
                if row.actor_type == "worker" {
                    Some("worker".to_string())
                } else if row.actor_type == "anonymous" {
                    Some("anonymous".to_string())
                } else if row.target_type.as_deref() == Some("user_email") {
                    row.target_id.clone()
                } else {
                    None
                }
            });
            Json(json!({
                "kind": "audit",
                "id": row.id,
                "created_at": row.created_at,
                "scope": audit_scope(&row.action, &row.actor_type),
                "level": audit_level(&row.action),
                "source": null,
                "action": row.action,
                "actor": actor,
                "actor_type": row.actor_type,
                "actor_user_id": row.actor_user_id,
                "target_type": row.target_type,
                "target_id": row.target_id,
                "correlation_id": row.correlation_id,
                "component": null,
                "message": null,
                "details": row.details,
            }))
            .into_response()
        }
        "technical" => {
            #[derive(FromRow)]
            struct TechnicalDetail {
                id: Uuid,
                created_at: DateTime<Utc>,
                level: String,
                source: String,
                component: String,
                message: String,
                fields: Value,
            }
            let row: Option<TechnicalDetail> = match sqlx::query_as(
                r#"
                SELECT id, created_at, level, source, component, message, fields
                FROM system_logs WHERE id = $1
                "#,
            )
            .bind(id)
            .fetch_optional(&state.pool)
            .await
            {
                Ok(row) => row,
                Err(_) => {
                    return error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "audit_query_failed",
                        "failed to load system log",
                    );
                }
            };
            let Some(row) = row else {
                return error(StatusCode::NOT_FOUND, "not_found", "system log not found");
            };
            Json(json!({
                "kind": "technical",
                "id": row.id,
                "created_at": row.created_at,
                "scope": "system",
                "level": row.level,
                "source": row.source,
                "action": null,
                "actor": null,
                "actor_type": null,
                "actor_user_id": null,
                "target_type": null,
                "target_id": null,
                "correlation_id": null,
                "component": row.component,
                "message": row.message,
                "fields": row.fields,
            }))
            .into_response()
        }
        _ => error(StatusCode::NOT_FOUND, "not_found", "log not found"),
    }
}
