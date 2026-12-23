use axum::extract::State;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{FromRow, PgConnection, PgPool};
use uuid::Uuid;

use crate::auth::{AppState, AuthUser, require_csrf, require_permission};
use crate::repositories::{audit, settings};
use crate::sync::full::SyncError;

use super::response;

pub const MAINTENANCE_KEY: &str = "maintenance_mode";
const DEFAULT_INTERVAL_SECONDS: i32 = 900;
const MAX_INTERVAL_SECONDS: i32 = 86_400;

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct MaintenanceSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ScheduleRecord {
    pub id: Uuid,
    pub connection_id: Uuid,
    pub interval_seconds: i32,
    pub timezone: String,
    pub is_paused: bool,
    pub job_type: String,
    pub next_run_at: Option<DateTime<Utc>>,
    pub last_dispatched_at: Option<DateTime<Utc>>,
    pub last_skipped_overlap_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UpdateScheduleInput {
    pub interval_seconds: Option<i32>,
    pub is_paused: Option<bool>,
    pub job_type: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UpdateMaintenanceInput {
    pub enabled: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct DispatchOutcome {
    pub due: usize,
    pub dispatched: Vec<Uuid>,
    pub skipped_overlap: Vec<Uuid>,
    pub skipped_maintenance: usize,
}

pub fn routes() -> axum::Router<AppState> {
    axum::Router::new()
        .route(
            "/api/admin/maintenance",
            axum::routing::get(get_maintenance).put(update_maintenance),
        )
        .route(
            "/api/connections/{id}/sync/schedule",
            axum::routing::get(get_schedule_handler).put(update_schedule_handler),
        )
}

fn valid_job_type(job_type: &str) -> bool {
    matches!(job_type, "full" | "incremental" | "reconcile")
}

fn sanitize_reason(reason: Option<String>) -> Option<String> {
    reason
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(200).collect())
}

pub async fn maintenance_state(
    conn: &mut PgConnection,
) -> Result<MaintenanceSettings, sqlx::Error> {
    let value = settings::get_setting(conn, MAINTENANCE_KEY).await?;
    Ok(value
        .and_then(|stored| serde_json::from_value::<MaintenanceSettings>(stored).ok())
        .unwrap_or_default())
}

pub async fn set_maintenance(
    pool: &PgPool,
    input: UpdateMaintenanceInput,
    actor: Uuid,
) -> Result<MaintenanceSettings, SyncError> {
    let settings = MaintenanceSettings {
        enabled: input.enabled,
        reason: if input.enabled {
            sanitize_reason(input.reason)
        } else {
            None
        },
    };
    let mut tx = pool.begin().await?;
    let value =
        serde_json::to_value(&settings).map_err(|_| SyncError::internal("invalid settings"))?;
    settings::set_setting(
        &mut tx,
        MAINTENANCE_KEY,
        &value,
        Some("Global maintenance mode; stops new sync job dispatch"),
        false,
    )
    .await?;
    audit::append(
        &mut tx,
        Some(actor),
        "settings.maintenance_updated",
        Some("app_setting"),
        Some(MAINTENANCE_KEY),
        Some(&json!({"enabled": settings.enabled, "reason": settings.reason})),
    )
    .await?;
    tx.commit().await?;
    Ok(settings)
}

pub async fn ensure_schedule(
    conn: &mut PgConnection,
    connection_id: Uuid,
) -> Result<ScheduleRecord, sqlx::Error> {
    sqlx::query(
        r#"
        INSERT INTO sync_schedules (connection_id, interval_seconds, job_type, next_run_at)
        VALUES ($1, $2, 'incremental', now())
        ON CONFLICT (connection_id) DO NOTHING
        "#,
    )
    .bind(connection_id)
    .bind(DEFAULT_INTERVAL_SECONDS)
    .execute(&mut *conn)
    .await?;
    get_schedule_conn(&mut *conn, connection_id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)
}

async fn get_schedule_conn(
    conn: &mut PgConnection,
    connection_id: Uuid,
) -> Result<Option<ScheduleRecord>, sqlx::Error> {
    sqlx::query_as::<_, ScheduleRecord>(
        r#"
        SELECT id, connection_id, interval_seconds, timezone, is_paused, job_type,
               next_run_at, last_dispatched_at, last_skipped_overlap_at, updated_at
        FROM sync_schedules
        WHERE connection_id = $1
        "#,
    )
    .bind(connection_id)
    .fetch_optional(&mut *conn)
    .await
}

pub async fn get_schedule(
    pool: &PgPool,
    connection_id: Uuid,
) -> Result<Option<ScheduleRecord>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    get_schedule_conn(&mut conn, connection_id).await
}

pub async fn update_schedule(
    pool: &PgPool,
    connection_id: Uuid,
    input: UpdateScheduleInput,
    actor: Uuid,
) -> Result<Option<ScheduleRecord>, SyncError> {
    if let Some(interval) = input.interval_seconds
        && !(1..=MAX_INTERVAL_SECONDS).contains(&interval)
    {
        return Err(SyncError::new(
            "invalid_interval",
            format!("interval_seconds must be between 1 and {MAX_INTERVAL_SECONDS}"),
        ));
    }
    if let Some(job_type) = input.job_type.as_deref()
        && !valid_job_type(job_type)
    {
        return Err(SyncError::new(
            "invalid_job_type",
            "job_type must be full, incremental, or reconcile",
        ));
    }

    let mut tx = pool.begin().await?;
    let connection_exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sharepoint_connections WHERE id = $1)")
            .bind(connection_id)
            .fetch_one(&mut *tx)
            .await?;
    if !connection_exists {
        return Ok(None);
    }
    let exists: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM sync_schedules WHERE connection_id = $1")
            .bind(connection_id)
            .fetch_optional(&mut *tx)
            .await?;
    if exists.is_none() {
        ensure_schedule(&mut tx, connection_id).await?;
    }
    sqlx::query(
        r#"
        UPDATE sync_schedules
        SET interval_seconds = COALESCE($2, interval_seconds),
            is_paused = COALESCE($3, is_paused),
            job_type = COALESCE($4, job_type),
            next_run_at = CASE
                WHEN $2 IS NOT NULL THEN now() + ($2::bigint * interval '1 second')
                WHEN $3 = true THEN next_run_at
                WHEN next_run_at IS NULL THEN now()
                ELSE next_run_at
            END
        WHERE connection_id = $1
        "#,
    )
    .bind(connection_id)
    .bind(input.interval_seconds)
    .bind(input.is_paused)
    .bind(input.job_type.clone())
    .execute(&mut *tx)
    .await?;
    let record = get_schedule_conn(&mut tx, connection_id).await?;
    audit::append(
        &mut tx,
        Some(actor),
        "settings.schedule_updated",
        Some("sharepoint_connection"),
        Some(&connection_id.to_string()),
        Some(&json!({
            "interval_seconds": input.interval_seconds,
            "is_paused": input.is_paused,
            "job_type": input.job_type,
        })),
    )
    .await?;
    tx.commit().await?;
    Ok(record)
}

pub async fn dispatch_due_schedules(
    pool: &PgPool,
    now: DateTime<Utc>,
) -> Result<DispatchOutcome, SyncError> {
    let mut outcome = DispatchOutcome::default();
    let mut tx = pool.begin().await?;
    let maintenance = maintenance_state(&mut tx).await?;
    let rows = sqlx::query_as::<_, ScheduleRecord>(
        r#"
        SELECT id, connection_id, interval_seconds, timezone, is_paused, job_type,
               next_run_at, last_dispatched_at, last_skipped_overlap_at, updated_at
        FROM sync_schedules
        WHERE is_paused = false AND next_run_at IS NOT NULL AND next_run_at <= $1
        ORDER BY next_run_at
        FOR UPDATE SKIP LOCKED
        "#,
    )
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;
    outcome.due = rows.len();

    for row in rows {
        let next_run = now + chrono::Duration::seconds(row.interval_seconds as i64);
        if maintenance.enabled {
            outcome.skipped_maintenance += 1;
            sqlx::query("UPDATE sync_schedules SET next_run_at = $2 WHERE id = $1")
                .bind(row.id)
                .bind(next_run)
                .execute(&mut *tx)
                .await?;
            continue;
        }

        let active: bool = sqlx::query_scalar(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM sync_runs
                WHERE connection_id = $1 AND status = 'running'
            ) OR EXISTS (
                SELECT 1 FROM sync_jobs
                WHERE connection_id = $1 AND status IN ('queued', 'running')
                  AND (locked_until IS NULL OR locked_until > $2)
            )
            "#,
        )
        .bind(row.connection_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await?;
        if active {
            outcome.skipped_overlap.push(row.connection_id);
            sqlx::query(
                "UPDATE sync_schedules SET next_run_at = $2, last_skipped_overlap_at = $3 WHERE id = $1",
            )
            .bind(row.id)
            .bind(next_run)
            .bind(now)
            .execute(&mut *tx)
            .await?;
            continue;
        }

        let job_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO sync_jobs (connection_id, job_type, status, payload, run_after)
            VALUES ($1, $2, 'queued', $3, $4)
            RETURNING id
            "#,
        )
        .bind(row.connection_id)
        .bind(row.job_type.clone())
        .bind(json!({"mode": row.job_type}))
        .bind(now)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE sync_schedules SET next_run_at = $2, last_dispatched_at = $3 WHERE id = $1",
        )
        .bind(row.id)
        .bind(next_run)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        outcome.dispatched.push(job_id);
    }

    tx.commit().await?;
    Ok(outcome)
}

async fn get_maintenance(State(state): State<AppState>, user: AuthUser) -> Response {
    if let Err(resp) = require_permission(&user, "settings.manage") {
        return resp;
    }
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => {
            return response(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "settings_query_failed",
                "failed to load maintenance mode",
            );
        }
    };
    match maintenance_state(&mut conn).await {
        Ok(settings) => axum::Json(settings).into_response(),
        Err(_) => response(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "settings_query_failed",
            "failed to load maintenance mode",
        ),
    }
}

async fn update_maintenance(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    user: AuthUser,
    axum::Json(input): axum::Json<UpdateMaintenanceInput>,
) -> Response {
    if let Err(resp) = require_permission(&user, "settings.manage") {
        return resp;
    }
    if let Err(resp) = require_csrf(&headers, &user) {
        return resp;
    }
    match set_maintenance(&state.pool, input, user.id).await {
        Ok(settings) => axum::Json(settings).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn get_schedule_handler(
    State(state): State<AppState>,
    user: AuthUser,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
) -> Response {
    if let Err(resp) = require_permission(&user, "logs.read") {
        return resp;
    }
    match get_schedule(&state.pool, id).await {
        Ok(Some(record)) => axum::Json(record).into_response(),
        Ok(None) => match super::connection_exists(&state.pool, id).await {
            Ok(true) => (
                axum::http::StatusCode::OK,
                axum::Json(None::<ScheduleRecord>),
            )
                .into_response(),
            Ok(false) => response(
                axum::http::StatusCode::NOT_FOUND,
                "connection_not_found",
                "connection not found",
            ),
            Err(_) => response(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "sync_schedule_query_failed",
                "failed to load sync schedule",
            ),
        },
        Err(_) => response(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "sync_schedule_query_failed",
            "failed to load sync schedule",
        ),
    }
}

async fn update_schedule_handler(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    user: AuthUser,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
    axum::Json(input): axum::Json<UpdateScheduleInput>,
) -> Response {
    if let Err(resp) = require_permission(&user, "sync.pause") {
        return resp;
    }
    if let Err(resp) = require_csrf(&headers, &user) {
        return resp;
    }
    match update_schedule(&state.pool, id, input, user.id).await {
        Ok(Some(record)) => axum::Json(record).into_response(),
        Ok(None) => response(
            axum::http::StatusCode::NOT_FOUND,
            "connection_not_found",
            "connection not found",
        ),
        Err(err) => err.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_job_types() {
        assert!(valid_job_type("full"));
        assert!(valid_job_type("incremental"));
        assert!(valid_job_type("reconcile"));
        assert!(!valid_job_type("drop"));
    }

    #[test]
    fn sanitizes_maintenance_reason() {
        assert_eq!(sanitize_reason(None), None);
        assert_eq!(sanitize_reason(Some("  ".to_string())), None);
        assert_eq!(
            sanitize_reason(Some("  planned upgrade  ".to_string())).as_deref(),
            Some("planned upgrade")
        );
    }
}
