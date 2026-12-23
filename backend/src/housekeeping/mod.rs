use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{
    Json, Router,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::auth::{AppState, AuthUser, require_csrf, require_permission};
use crate::repositories::{audit, settings};

const RETENTION_KEY: &str = "retention.settings";
const LAST_REPORT_KEY: &str = "housekeeping.last_report";
const ADVISORY_LOCK: &str = "listbridge.housekeeping";

fn default_system_log_days() -> i64 {
    14
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RetentionSettings {
    pub audit_days: i64,
    pub notification_days: i64,
    pub sync_days: i64,
    pub session_days: i64,
    #[serde(default = "default_system_log_days")]
    pub system_log_days: i64,
}

impl Default for RetentionSettings {
    fn default() -> Self {
        Self {
            audit_days: 90,
            notification_days: 30,
            sync_days: 30,
            session_days: 30,
            system_log_days: default_system_log_days(),
        }
    }
}

impl RetentionSettings {
    pub fn validate(&self) -> Result<(), &'static str> {
        for value in [
            self.audit_days,
            self.notification_days,
            self.sync_days,
            self.session_days,
            self.system_log_days,
        ] {
            if !(1..=3650).contains(&value) {
                return Err("retention days must be between 1 and 3650");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct HousekeepingReport {
    pub trigger: String,
    pub ran_at: DateTime<Utc>,
    pub retention: RetentionSettings,
    pub audit_logs_deleted: u64,
    pub notification_events_deleted: u64,
    pub sync_runs_deleted: u64,
    pub sync_jobs_deleted: u64,
    pub schema_changes_deleted: u64,
    pub system_logs_deleted: u64,
    pub stale_runs_failed: u64,
    pub sessions_deleted: u64,
    pub login_attempts_deleted: u64,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/settings/retention",
            get(get_retention).put(update_retention),
        )
        .route("/api/settings/housekeeping/run", post(run_now))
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

pub async fn load_retention(conn: &mut PgConnection) -> Result<RetentionSettings, sqlx::Error> {
    let value = settings::get_setting(&mut *conn, RETENTION_KEY).await?;
    Ok(value
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

async fn get_retention(State(state): State<AppState>, user: AuthUser) -> Response {
    if let Err(response) = require_permission(&user, "settings.manage") {
        return response;
    }
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => return internal("database unavailable"),
    };
    match load_retention(&mut conn).await {
        Ok(settings) => Json(settings).into_response(),
        Err(_) => internal("failed to load retention settings"),
    }
}

async fn update_retention(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Json(input): Json<RetentionSettings>,
) -> Response {
    if let Err(response) = require_permission(&user, "settings.manage") {
        return response;
    }
    if let Err(response) = require_csrf(&headers, &user) {
        return response;
    }
    if let Err(message) = input.validate() {
        return error(StatusCode::BAD_REQUEST, "invalid_retention", message);
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal("database unavailable"),
    };
    let value = match serde_json::to_value(&input) {
        Ok(value) => value,
        Err(_) => return internal("failed to serialize retention settings"),
    };
    if settings::set_setting(
        &mut tx,
        RETENTION_KEY,
        &value,
        Some("Log and event retention in days"),
        false,
    )
    .await
    .is_err()
    {
        return internal("failed to save retention settings");
    }
    let _ = audit::append(
        &mut tx,
        Some(user.id),
        "retention.updated",
        Some("app_setting"),
        Some(RETENTION_KEY),
        Some(&value),
    )
    .await;
    match tx.commit().await {
        Ok(()) => Json(input).into_response(),
        Err(_) => internal("failed to commit retention settings"),
    }
}

async fn run_now(State(state): State<AppState>, headers: HeaderMap, user: AuthUser) -> Response {
    if let Err(response) = require_permission(&user, "settings.manage") {
        return response;
    }
    if let Err(response) = require_csrf(&headers, &user) {
        return response;
    }
    match run_housekeeping(&state.pool, "manual", Some(user.id)).await {
        Ok(report) => Json(json!({
            "ok": true,
            "skipped": report.is_none(),
            "report": report,
        }))
        .into_response(),
        Err(_) => internal("housekeeping failed"),
    }
}

pub async fn run_housekeeping(
    pool: &PgPool,
    trigger: &str,
    actor_user_id: Option<Uuid>,
) -> Result<Option<HousekeepingReport>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtext($1)::bigint)")
        .bind(ADVISORY_LOCK)
        .fetch_one(&mut *tx)
        .await?;
    if !locked {
        tx.rollback().await?;
        return Ok(None);
    }
    let retention = load_retention(&mut tx).await?;
    retention.validate().map_err(|message| {
        sqlx::Error::Protocol(format!("invalid retention settings: {message}"))
    })?;

    let stale_runs_failed = sqlx::query(
        r#"
        UPDATE sync_runs
        SET status = 'failed',
            error_code = 'abandoned',
            finished_at = now()
        WHERE status = 'running'
          AND heartbeat_at < now() - interval '6 hours'
        "#,
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();

    let audit_logs_deleted =
        sqlx::query("DELETE FROM audit_logs WHERE created_at < now() - make_interval(days => $1)")
            .bind(retention.audit_days as i32)
            .execute(&mut *tx)
            .await?
            .rows_affected();

    let notification_events_deleted = sqlx::query(
        "DELETE FROM notification_events WHERE status IN ('sent', 'failed') AND created_at < now() - make_interval(days => $1)",
    )
    .bind(retention.notification_days as i32)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    let sync_runs_deleted = sqlx::query(
        "DELETE FROM sync_runs WHERE status IN ('success', 'failed') AND created_at < now() - make_interval(days => $1)",
    )
    .bind(retention.sync_days as i32)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    let sync_jobs_deleted = sqlx::query(
        r#"
        DELETE FROM sync_jobs
        WHERE status IN ('done', 'failed')
          AND COALESCE(finished_at, updated_at) < now() - make_interval(days => $1)
          AND NOT EXISTS (SELECT 1 FROM sync_runs r WHERE r.job_id = sync_jobs.id)
        "#,
    )
    .bind(retention.sync_days as i32)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    let schema_changes_deleted = sqlx::query(
        "DELETE FROM schema_changes WHERE created_at < now() - make_interval(days => $1)",
    )
    .bind(retention.audit_days as i32)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    let system_logs_deleted =
        sqlx::query("DELETE FROM system_logs WHERE created_at < now() - make_interval(days => $1)")
            .bind(retention.system_log_days as i32)
            .execute(&mut *tx)
            .await?
            .rows_affected();

    let sessions_deleted = sqlx::query(
        "DELETE FROM sessions WHERE expires_at < now() OR created_at < now() - make_interval(days => $1)",
    )
    .bind(retention.session_days as i32)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    let login_attempts_deleted = sqlx::query(
        "DELETE FROM login_attempts WHERE attempted_at < now() - make_interval(days => $1)",
    )
    .bind(retention.session_days as i32)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    let report = HousekeepingReport {
        trigger: trigger.to_string(),
        ran_at: Utc::now(),
        retention,
        audit_logs_deleted,
        notification_events_deleted,
        sync_runs_deleted,
        sync_jobs_deleted,
        schema_changes_deleted,
        system_logs_deleted,
        stale_runs_failed,
        sessions_deleted,
        login_attempts_deleted,
    };
    let details =
        serde_json::to_value(&report).map_err(|err| sqlx::Error::Protocol(err.to_string()))?;
    if let Some(actor) = actor_user_id {
        audit::append(
            &mut tx,
            Some(actor),
            "housekeeping.completed",
            Some("system"),
            None,
            Some(&details),
        )
        .await?;
    } else {
        audit::append_system(
            &mut tx,
            "housekeeping.completed",
            Some("system"),
            None,
            Some(&details),
        )
        .await?;
    }
    settings::set_setting(
        &mut tx,
        LAST_REPORT_KEY,
        &details,
        Some("Last housekeeping report"),
        false,
    )
    .await?;
    tx.commit().await?;
    Ok(Some(report))
}

#[cfg(test)]
mod tests {
    use super::RetentionSettings;

    #[test]
    fn retention_defaults_and_bounds_are_safe() {
        let defaults = RetentionSettings::default();
        assert!(defaults.validate().is_ok());
        assert_eq!(defaults.audit_days, 90);
        let invalid = RetentionSettings {
            audit_days: 0,
            ..RetentionSettings::default()
        };
        assert!(invalid.validate().is_err());
        let too_large = RetentionSettings {
            sync_days: 3651,
            ..RetentionSettings::default()
        };
        assert!(too_large.validate().is_err());
    }
}
