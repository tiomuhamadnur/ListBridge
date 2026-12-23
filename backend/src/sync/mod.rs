pub mod full;
pub mod incremental;
pub mod queue;
pub mod scheduler;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::get, routing::post};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::{AppState, AuthUser, require_csrf, require_permission};
use crate::connections::graph_client_for_connection;
use crate::graph::GraphClient;
use crate::repositories::sync as sync_repo;
use crate::schema::{self, MetadataContext};

pub use full::{FullSyncOptions, FullSyncResult, FullSyncStats, RunOrigin, SyncError};
pub use incremental::{IncrementalSyncOptions, IncrementalSyncResult};

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct SyncRunErrorRecord {
    pub id: Uuid,
    pub error_code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
    pub occurred_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
struct SyncRunRow {
    pub id: Uuid,
    pub connection_id: Uuid,
    pub status: String,
    pub trigger: Option<String>,
    pub run_type: String,
    pub fallback_reason: Option<String>,
    pub items_read: i32,
    pub items_written: i32,
    pub items_deleted: i32,
    pub items_inserted: i32,
    pub items_updated: i32,
    pub items_skipped: i32,
    pub pages_read: i32,
    pub batches_applied: i32,
    pub retry_count: i32,
    pub throttling_count: i32,
    pub schema_version: Option<i32>,
    pub error_code: Option<String>,
    pub correlation_id: Uuid,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncRunRecord {
    pub id: Uuid,
    pub connection_id: Uuid,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    pub run_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<String>,
    pub items_read: i32,
    pub items_written: i32,
    pub items_deleted: i32,
    pub items_inserted: i32,
    pub items_updated: i32,
    pub items_skipped: i32,
    pub pages_read: i32,
    pub batches_applied: i32,
    pub retry_count: i32,
    pub throttling_count: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub correlation_id: Uuid,
    pub started_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub errors: Vec<SyncRunErrorRecord>,
}

impl From<SyncRunRow> for SyncRunRecord {
    fn from(row: SyncRunRow) -> Self {
        Self {
            id: row.id,
            connection_id: row.connection_id,
            status: row.status,
            trigger: row.trigger,
            run_type: row.run_type,
            fallback_reason: row.fallback_reason,
            items_read: row.items_read,
            items_written: row.items_written,
            items_deleted: row.items_deleted,
            items_inserted: row.items_inserted,
            items_updated: row.items_updated,
            items_skipped: row.items_skipped,
            pages_read: row.pages_read,
            batches_applied: row.batches_applied,
            retry_count: row.retry_count,
            throttling_count: row.throttling_count,
            schema_version: row.schema_version,
            error_code: row.error_code,
            correlation_id: row.correlation_id,
            started_at: row.started_at,
            finished_at: row.finished_at,
            errors: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncStateResponse {
    pub connection_id: Uuid,
    pub has_cursor: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_supported: Option<bool>,
    pub status: String,
    pub consecutive_failures: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_success_at: Option<DateTime<Utc>>,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/connections/{id}/sync/full", post(start_full_sync))
        .route(
            "/api/connections/{id}/sync/incremental",
            post(start_incremental_sync),
        )
        .route(
            "/api/connections/{id}/sync/reconcile",
            post(start_reconciliation),
        )
        .route("/api/connections/{id}/sync/state", get(get_sync_state))
        .route("/api/connections/{id}/sync/runs", get(list_sync_runs))
        .route(
            "/api/connections/{id}/sync/runs/{run_id}",
            get(get_sync_run),
        )
        .route("/api/connections/{id}/sync/jobs", get(list_sync_jobs))
        .merge(scheduler::routes())
}

fn response(status: StatusCode, code: &'static str, message: impl Into<String>) -> Response {
    (
        status,
        Json(serde_json::json!({"error": code, "message": message.into()})),
    )
        .into_response()
}

async fn prepare_context_client(
    state: &AppState,
    id: Uuid,
) -> Result<
    (
        MetadataContext,
        GraphClient<crate::graph::ropc::RopcAuthProvider>,
    ),
    Response,
> {
    let context = schema::load_context(state, id).await?;
    let client = graph_client_for_connection(state, &context.encrypted).await?;
    Ok((context, client))
}

fn parse_options<T: serde::de::DeserializeOwned + Default>(body: &Bytes) -> Result<T, Response> {
    if body.is_empty() {
        return Ok(T::default());
    }
    serde_json::from_slice(body).map_err(|error| {
        response(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            error.to_string(),
        )
    })
}

async fn maintenance_blocked(pool: &sqlx::PgPool) -> Option<Response> {
    let mut conn = match pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => {
            return Some(response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "settings_query_failed",
                "failed to load maintenance mode",
            ));
        }
    };
    match scheduler::maintenance_state(&mut conn).await {
        Ok(state) if state.enabled => Some(response(
            StatusCode::SERVICE_UNAVAILABLE,
            "maintenance_mode",
            state
                .reason
                .unwrap_or_else(|| "system is in maintenance mode".to_string()),
        )),
        Ok(_) => None,
        Err(_) => Some(response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "settings_query_failed",
            "failed to load maintenance mode",
        )),
    }
}

async fn start_full_sync(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(resp) = require_permission(&user, "sync.run") {
        return resp;
    }
    if let Err(resp) = require_csrf(&headers, &user) {
        return resp;
    }
    if let Some(resp) = maintenance_blocked(&state.pool).await {
        return resp;
    }
    let options: FullSyncOptions = match parse_options(&body) {
        Ok(options) => options,
        Err(resp) => return resp,
    };
    let (context, client) = match prepare_context_client(&state, id).await {
        Ok(prepared) => prepared,
        Err(resp) => return resp,
    };
    match full::run_full_sync(
        &state.pool,
        id,
        RunOrigin::manual(user.id),
        &context,
        &client,
        options,
    )
    .await
    {
        Ok(result) => (StatusCode::OK, Json(result)).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn start_incremental_sync(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(resp) = require_permission(&user, "sync.run") {
        return resp;
    }
    if let Err(resp) = require_csrf(&headers, &user) {
        return resp;
    }
    if let Some(resp) = maintenance_blocked(&state.pool).await {
        return resp;
    }
    let options: IncrementalSyncOptions = match parse_options(&body) {
        Ok(options) => options,
        Err(resp) => return resp,
    };
    let (context, client) = match prepare_context_client(&state, id).await {
        Ok(prepared) => prepared,
        Err(resp) => return resp,
    };
    match incremental::run_incremental(
        &state.pool,
        id,
        RunOrigin::manual(user.id),
        &context,
        &client,
        options,
    )
    .await
    {
        Ok(result) => (StatusCode::OK, Json(result)).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn start_reconciliation(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(resp) = require_permission(&user, "sync.run") {
        return resp;
    }
    if let Err(resp) = require_csrf(&headers, &user) {
        return resp;
    }
    if let Some(resp) = maintenance_blocked(&state.pool).await {
        return resp;
    }
    let options: IncrementalSyncOptions = match parse_options(&body) {
        Ok(options) => options,
        Err(resp) => return resp,
    };
    let (context, client) = match prepare_context_client(&state, id).await {
        Ok(prepared) => prepared,
        Err(resp) => return resp,
    };
    match incremental::run_reconciliation(
        &state.pool,
        id,
        RunOrigin::manual(user.id),
        &context,
        &client,
        options,
    )
    .await
    {
        Ok(result) => (StatusCode::OK, Json(result)).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn connection_exists(pool: &sqlx::PgPool, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sharepoint_connections WHERE id = $1)")
        .bind(id)
        .fetch_one(pool)
        .await
}

async fn get_sync_state(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(resp) = require_permission(&user, "logs.read") {
        return resp;
    }
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => {
            return response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "sync_state_query_failed",
                "failed to load sync state",
            );
        }
    };
    let state_row = match sync_repo::get_state(&mut conn, id).await {
        Ok(Some(row)) => row,
        Ok(None) => {
            return match connection_exists(&state.pool, id).await {
                Ok(true) => {
                    (StatusCode::OK, Json(Option::<SyncStateResponse>::None)).into_response()
                }
                Ok(false) => response(
                    StatusCode::NOT_FOUND,
                    "connection_not_found",
                    "connection not found",
                ),
                Err(_) => response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "sync_state_query_failed",
                    "failed to load sync state",
                ),
            };
        }
        Err(_) => {
            return response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "sync_state_query_failed",
                "failed to load sync state",
            );
        }
    };
    (
        StatusCode::OK,
        Json(SyncStateResponse {
            connection_id: state_row.connection_id,
            has_cursor: state_row.delta_link.is_some() || state_row.last_cursor.is_some(),
            delta_supported: state_row.delta_supported,
            status: state_row.status,
            consecutive_failures: state_row.consecutive_failures,
            last_success_at: state_row.last_success_at,
        }),
    )
        .into_response()
}

async fn load_run_errors(
    pool: &sqlx::PgPool,
    run_id: Uuid,
) -> Result<Vec<SyncRunErrorRecord>, sqlx::Error> {
    sqlx::query_as::<_, SyncRunErrorRecord>(
        "SELECT id, error_code, message, details, occurred_at FROM sync_run_errors WHERE run_id = $1 ORDER BY occurred_at DESC",
    )
    .bind(run_id)
    .fetch_all(pool)
    .await
}

#[derive(Debug, Deserialize)]
struct RunListQuery {
    #[serde(default = "default_run_limit")]
    limit: i64,
}

fn default_run_limit() -> i64 {
    50
}

async fn list_sync_runs(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<RunListQuery>,
) -> Response {
    if let Err(resp) = require_permission(&user, "logs.read") {
        return resp;
    }
    let limit = query.limit.clamp(1, 100);
    let mut runs: Vec<SyncRunRecord> = match sqlx::query_as::<_, SyncRunRow>(
        r#"
        SELECT id, connection_id, status, trigger, run_type, fallback_reason,
               items_read, items_written, items_deleted,
               items_inserted, items_updated, items_skipped,
               pages_read, batches_applied, retry_count, throttling_count,
               schema_version, error_code, correlation_id, started_at, finished_at
        FROM sync_runs
        WHERE connection_id = $1
        ORDER BY started_at DESC
        LIMIT $2
        "#,
    )
    .bind(id)
    .bind(limit)
    .fetch_all(&state.pool)
    .await
    {
        Ok(rows) => rows.into_iter().map(SyncRunRecord::from).collect(),
        Err(error) => {
            tracing::warn!(error = %error, "failed to list sync runs");
            return response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "sync_runs_query_failed",
                "failed to load sync runs",
            );
        }
    };
    for run in &mut runs {
        match load_run_errors(&state.pool, run.id).await {
            Ok(errors) => run.errors = errors,
            Err(error) => {
                tracing::warn!(error = %error, "failed to load sync run errors");
                return response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "sync_run_errors_query_failed",
                    "failed to load sync run errors",
                );
            }
        }
    }
    (StatusCode::OK, Json(runs)).into_response()
}

async fn get_sync_run(
    State(state): State<AppState>,
    user: AuthUser,
    Path((id, run_id)): Path<(Uuid, Uuid)>,
) -> Response {
    if let Err(resp) = require_permission(&user, "logs.read") {
        return resp;
    }
    let mut run = match sqlx::query_as::<_, SyncRunRow>(
        r#"
        SELECT id, connection_id, status, trigger, run_type, fallback_reason,
               items_read, items_written, items_deleted,
               items_inserted, items_updated, items_skipped,
               pages_read, batches_applied, retry_count, throttling_count,
               schema_version, error_code, correlation_id, started_at, finished_at
        FROM sync_runs
        WHERE connection_id = $1 AND id = $2
        "#,
    )
    .bind(id)
    .bind(run_id)
    .fetch_optional(&state.pool)
    .await
    {
        Ok(Some(row)) => SyncRunRecord::from(row),
        Ok(None) => {
            return response(
                StatusCode::NOT_FOUND,
                "sync_run_not_found",
                "sync run not found",
            );
        }
        Err(error) => {
            tracing::warn!(error = %error, "failed to load sync run");
            return response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "sync_run_query_failed",
                "failed to load sync run",
            );
        }
    };
    match load_run_errors(&state.pool, run.id).await {
        Ok(errors) => run.errors = errors,
        Err(error) => {
            tracing::warn!(error = %error, "failed to load sync run errors");
            return response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "sync_run_errors_query_failed",
                "failed to load sync run errors",
            );
        }
    }
    (StatusCode::OK, Json(run)).into_response()
}

async fn list_sync_jobs(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<RunListQuery>,
) -> Response {
    if let Err(resp) = require_permission(&user, "logs.read") {
        return resp;
    }
    let limit = query.limit.clamp(1, 100);
    match sqlx::query_as::<_, queue::SyncJobRecord>(
        r#"
        SELECT id, connection_id, job_type, status, priority, payload, attempts,
               max_attempts, run_after, locked_by, locked_until, last_error_code,
               last_error_message, started_at, finished_at, correlation_id,
               created_at, updated_at
        FROM sync_jobs
        WHERE connection_id = $1
        ORDER BY created_at DESC
        LIMIT $2
        "#,
    )
    .bind(id)
    .bind(limit)
    .fetch_all(&state.pool)
    .await
    {
        Ok(jobs) => (StatusCode::OK, Json(jobs)).into_response(),
        Err(error) => {
            tracing::warn!(error = %error, "failed to list sync jobs");
            response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "sync_jobs_query_failed",
                "failed to load sync jobs",
            )
        }
    }
}
