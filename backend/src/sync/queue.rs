use std::future::Future;
use std::time::Duration;

use axum::http::StatusCode;
use axum::response::Response;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::auth::AppState;
use crate::connections::graph_client_for_connection;
use crate::graph::DEFAULT_GRAPH_BASE;
use crate::housekeeping;
use crate::notifications::{self, NotificationWorker};
use crate::schema;
use crate::sync::full::{self, FullSyncOptions, RunOrigin, SyncError};
use crate::sync::incremental::{self, IncrementalSyncOptions};
use crate::sync::scheduler;

pub const DEFAULT_LEASE_SECONDS: i64 = 120;
pub const DEFAULT_POLL_SECONDS: u64 = 1;
const MAX_BACKOFF_SECONDS: i64 = 300;
const MAX_THROTTLE_RETRY_SECONDS: i64 = 60;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct SyncJobRecord {
    pub id: Uuid,
    pub connection_id: Uuid,
    pub job_type: String,
    pub status: String,
    pub priority: i32,
    pub payload: Value,
    pub attempts: i32,
    pub max_attempts: i32,
    pub run_after: DateTime<Utc>,
    pub locked_by: Option<String>,
    pub locked_until: Option<DateTime<Utc>>,
    pub last_error_code: Option<String>,
    pub last_error_message: Option<String>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub correlation_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct JobOutcome {
    pub requeued: bool,
    pub retry_after_seconds: i64,
}

pub fn retry_delay_seconds(attempt: i32, retry_after: Option<u64>) -> i64 {
    let exp = 2_i64
        .saturating_pow(attempt.clamp(1, 8) as u32)
        .min(MAX_BACKOFF_SECONDS);
    match retry_after {
        Some(seconds) => (seconds as i64)
            .clamp(1, MAX_THROTTLE_RETRY_SECONDS)
            .max(exp.min(MAX_THROTTLE_RETRY_SECONDS)),
        None => exp,
    }
}

pub async fn claim_next_job(
    pool: &PgPool,
    worker_id: &str,
    lease_seconds: i64,
    now: DateTime<Utc>,
) -> Result<Option<SyncJobRecord>, SyncError> {
    let locked_until = now + chrono::Duration::seconds(lease_seconds);
    let mut tx = pool.begin().await?;
    let maintenance = scheduler::maintenance_state(&mut tx).await?;
    if maintenance.enabled {
        tx.commit().await?;
        return Ok(None);
    }
    sqlx::query(
        r#"
        UPDATE sync_runs r
        SET status = 'failed',
            error_code = 'worker_lost',
            finished_at = now(),
            heartbeat_at = now()
        FROM sync_jobs j
        WHERE r.job_id = j.id
          AND r.status = 'running'
          AND j.status = 'running'
          AND j.locked_until IS NOT NULL
          AND j.locked_until <= $1
        "#,
    )
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        r#"
        UPDATE sync_jobs
        SET status = 'failed',
            locked_by = NULL,
            locked_until = NULL,
            finished_at = now(),
            last_error_code = 'lease_expired',
            last_error_message = 'worker lease expired',
            updated_at = now()
        WHERE status = 'running'
          AND locked_until IS NOT NULL
          AND locked_until <= $1
          AND attempts >= max_attempts
        "#,
    )
    .bind(now)
    .execute(&mut *tx)
    .await?;

    let claimed = sqlx::query_as::<_, SyncJobRecord>(
        r#"
        WITH candidate AS (
            SELECT id
            FROM sync_jobs
            WHERE status IN ('queued', 'running')
              AND attempts < max_attempts
              AND run_after <= $1
              AND (locked_until IS NULL OR locked_until <= $1)
              AND NOT EXISTS (
                  SELECT 1 FROM sync_runs r
                  WHERE r.connection_id = sync_jobs.connection_id AND r.status = 'running'
              )
              AND NOT EXISTS (
                  SELECT 1 FROM sync_jobs other
                  WHERE other.connection_id = sync_jobs.connection_id
                    AND other.id <> sync_jobs.id
                    AND other.status = 'running'
                    AND other.locked_until > $1
              )
            ORDER BY priority DESC, run_after ASC, created_at ASC
            FOR UPDATE SKIP LOCKED
            LIMIT 1
        )
        UPDATE sync_jobs j
        SET status = 'running',
            locked_by = $2,
            locked_until = $3,
            attempts = j.attempts + 1,
            started_at = COALESCE(j.started_at, $1),
            finished_at = NULL,
            updated_at = now()
        FROM candidate
        WHERE j.id = candidate.id
        RETURNING j.id, j.connection_id, j.job_type, j.status, j.priority, j.payload,
                  j.attempts, j.max_attempts, j.run_after, j.locked_by, j.locked_until,
                  j.last_error_code, j.last_error_message, j.started_at, j.finished_at,
                  j.correlation_id, j.created_at, j.updated_at
        "#,
    )
    .bind(now)
    .bind(worker_id)
    .bind(locked_until)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(claimed)
}

pub async fn renew_job_lease(
    pool: &PgPool,
    job_id: Uuid,
    worker_id: &str,
    lease_seconds: i64,
) -> Result<bool, SyncError> {
    let locked_until = Utc::now() + chrono::Duration::seconds(lease_seconds);
    let affected = sqlx::query(
        r#"
        UPDATE sync_jobs
        SET locked_until = $3, updated_at = now()
        WHERE id = $1 AND status = 'running' AND locked_by = $2
        "#,
    )
    .bind(job_id)
    .bind(worker_id)
    .bind(locked_until)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected > 0)
}

pub async fn complete_job(pool: &PgPool, job_id: Uuid, worker_id: &str) -> Result<bool, SyncError> {
    let affected = sqlx::query(
        r#"
        UPDATE sync_jobs
        SET status = 'done',
            locked_by = NULL,
            locked_until = NULL,
            finished_at = now(),
            last_error_code = NULL,
            last_error_message = NULL,
            retry_after_seconds = NULL,
            updated_at = now()
        WHERE id = $1 AND status = 'running' AND locked_by = $2
        "#,
    )
    .bind(job_id)
    .bind(worker_id)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected > 0)
}

pub async fn fail_job(
    pool: &PgPool,
    job_id: Uuid,
    worker_id: &str,
    error_code: &str,
    message: &str,
    retry_after: Option<u64>,
) -> Result<JobOutcome, SyncError> {
    let mut tx = pool.begin().await?;
    let row: Option<(i32, i32)> = sqlx::query_as(
        "SELECT attempts, max_attempts FROM sync_jobs WHERE id = $1 AND status = 'running' AND locked_by = $2",
    )
    .bind(job_id)
    .bind(worker_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((attempts, max_attempts)) = row else {
        tx.commit().await?;
        return Ok(JobOutcome::default());
    };

    let requeued = attempts < max_attempts;
    let delay = retry_delay_seconds(attempts, retry_after);
    if requeued {
        sqlx::query(
            r#"
            UPDATE sync_jobs
            SET status = 'queued',
                run_after = now() + ($3::bigint * interval '1 second'),
                locked_by = NULL,
                locked_until = NULL,
                started_at = NULL,
                retry_after_seconds = $3,
                last_error_code = $4,
                last_error_message = $5,
                updated_at = now()
            WHERE id = $1 AND status = 'running' AND locked_by = $2
            "#,
        )
        .bind(job_id)
        .bind(worker_id)
        .bind(delay)
        .bind(error_code)
        .bind(message)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query(
            r#"
            UPDATE sync_jobs
            SET status = 'failed',
                locked_by = NULL,
                locked_until = NULL,
                finished_at = now(),
                retry_after_seconds = NULL,
                last_error_code = $3,
                last_error_message = $4,
                updated_at = now()
            WHERE id = $1 AND status = 'running' AND locked_by = $2
            "#,
        )
        .bind(job_id)
        .bind(worker_id)
        .bind(error_code)
        .bind(message)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(JobOutcome {
        requeued,
        retry_after_seconds: if requeued { delay } else { 0 },
    })
}

async fn prepare_error(response: Response) -> SyncError {
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap_or_default();
    let value: Value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}));
    let code = match status {
        StatusCode::NOT_FOUND => "connection_not_found",
        StatusCode::SERVICE_UNAVAILABLE => "graph_not_configured",
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => "graph_permission_denied",
        _ => "sync_job_prepare_failed",
    };
    let message = value
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("failed to prepare scheduled synchronization")
        .to_string();
    SyncError {
        code,
        message,
        status,
        retry_after_seconds: None,
    }
}

async fn map_response<T>(result: Result<T, Response>) -> Result<T, SyncError> {
    match result {
        Ok(value) => Ok(value),
        Err(response) => Err(prepare_error(response).await),
    }
}

pub async fn execute_job(
    pool: &PgPool,
    state: &AppState,
    job: &SyncJobRecord,
) -> Result<(), SyncError> {
    let mode = job
        .payload
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or(job.job_type.as_str());
    let origin = RunOrigin::scheduled(job.id);
    let context = map_response(schema::load_context(state, job.connection_id).await).await?;
    let client = map_response(graph_client_for_connection(state, &context.encrypted).await).await?;

    match mode {
        "full" => {
            let options: FullSyncOptions =
                serde_json::from_value(job.payload.clone()).unwrap_or_default();
            full::run_full_sync(pool, job.connection_id, origin, &context, &client, options)
                .await?;
        }
        "incremental" => {
            let options: IncrementalSyncOptions =
                serde_json::from_value(job.payload.clone()).unwrap_or_default();
            incremental::run_incremental(
                pool,
                job.connection_id,
                origin,
                &context,
                &client,
                options,
            )
            .await?;
        }
        "reconcile" => {
            let options: IncrementalSyncOptions =
                serde_json::from_value(job.payload.clone()).unwrap_or_default();
            incremental::run_reconciliation(
                pool,
                job.connection_id,
                origin,
                &context,
                &client,
                options,
            )
            .await?;
        }
        _ => {
            return Err(SyncError::new(
                "invalid_job_type",
                "unknown scheduled synchronization mode",
            ));
        }
    }
    Ok(())
}

pub async fn process_job(
    pool: &PgPool,
    state: &AppState,
    job: &SyncJobRecord,
    worker_id: &str,
    lease_seconds: i64,
) -> JobOutcome {
    let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel::<()>();
    let heartbeat_pool = pool.clone();
    let heartbeat_worker = worker_id.to_string();
    let heartbeat_job = job.id;
    let heartbeat = tokio::spawn(async move {
        let period = Duration::from_secs((lease_seconds / 3).clamp(1, 30) as u64);
        let mut interval = tokio::time::interval(period);
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    if let Err(err) = renew_job_lease(
                        &heartbeat_pool,
                        heartbeat_job,
                        &heartbeat_worker,
                        lease_seconds,
                    ).await {
                        tracing::warn!(error = %err.message, "job lease renewal failed");
                    }
                }
                _ = &mut stop_rx => break,
            }
        }
    });

    let result = execute_job(pool, state, job).await;
    let _ = stop_tx.send(());
    let _ = heartbeat.await;

    match result {
        Ok(()) => match complete_job(pool, job.id, worker_id).await {
            Ok(true) => {
                tracing::info!(job_id = %job.id, connection_id = %job.connection_id, "sync job completed");
                JobOutcome::default()
            }
            Ok(false) => {
                tracing::warn!(job_id = %job.id, "sync job lease lost before completion");
                JobOutcome::default()
            }
            Err(err) => {
                tracing::warn!(error = %err.message, "failed to complete sync job");
                JobOutcome::default()
            }
        },
        Err(err) => {
            tracing::warn!(
                job_id = %job.id,
                error_code = err.code,
                "sync job failed"
            );
            match fail_job(
                pool,
                job.id,
                worker_id,
                err.code,
                &err.message,
                err.retry_after_seconds,
            )
            .await
            {
                Ok(outcome) => outcome,
                Err(db_err) => {
                    tracing::warn!(error = %db_err.message, "failed to record sync job failure");
                    JobOutcome::default()
                }
            }
        }
    }
}

fn write_worker_heartbeat() {
    let path = std::env::var("LISTBRIDGE_WORKER_HEARTBEAT_FILE")
        .unwrap_or_else(|_| "/tmp/worker_heartbeat".to_string());
    let _ = std::fs::write(path, Utc::now().timestamp().to_string());
}

pub async fn run_worker_loop(
    pool: PgPool,
    state: AppState,
    worker_id: String,
    shutdown: impl Future<Output = ()>,
) {
    let mut ticker = tokio::time::interval(Duration::from_secs(DEFAULT_POLL_SECONDS));
    let mut housekeeping_ticker = tokio::time::interval(Duration::from_secs(3600));
    housekeeping_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let notification_worker = NotificationWorker {
        pool: pool.clone(),
        encryption_key: state.encryption_key.clone(),
    };
    tokio::pin!(shutdown);
    let heartbeat_task = tokio::spawn(async {
        loop {
            write_worker_heartbeat();
            tokio::time::sleep(Duration::from_secs(15)).await;
        }
    });
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                match scheduler::dispatch_due_schedules(&pool, Utc::now()).await {
                    Ok(outcome) if outcome.dispatched.is_empty()
                        && outcome.skipped_overlap.is_empty()
                        && outcome.skipped_maintenance == 0 => {}
                    Ok(outcome) => tracing::info!(
                        due = outcome.due,
                        dispatched = outcome.dispatched.len(),
                        skipped_overlap = outcome.skipped_overlap.len(),
                        skipped_maintenance = outcome.skipped_maintenance,
                        "scheduler tick processed"
                    ),
                    Err(err) => tracing::warn!(error = %err.message, "scheduler tick failed"),
                }
                loop {
                    match claim_next_job(&pool, &worker_id, DEFAULT_LEASE_SECONDS, Utc::now()).await {
                        Ok(Some(job)) => {
                            process_job(&pool, &state, &job, &worker_id, DEFAULT_LEASE_SECONDS).await;
                        }
                        Ok(None) => break,
                        Err(err) => {
                            tracing::warn!(error = %err.message, "job claim failed");
                            break;
                        }
                    }
                }
                match notifications::process_due(&notification_worker, 10).await {
                    Ok(0) => {}
                    Ok(processed) => tracing::info!(processed, "notification events processed"),
                    Err(err) => tracing::warn!(error = %err, "notification processing failed"),
                }
            }
            _ = housekeeping_ticker.tick() => {
                match housekeeping::run_housekeeping(&pool, "scheduler", None).await {
                    Ok(Some(report)) => tracing::info!(
                        audit_logs = report.audit_logs_deleted,
                        notification_events = report.notification_events_deleted,
                        sync_runs = report.sync_runs_deleted,
                        sync_jobs = report.sync_jobs_deleted,
                        schema_changes = report.schema_changes_deleted,
                        stale_runs = report.stale_runs_failed,
                        "housekeeping completed"
                    ),
                    Ok(None) => {}
                    Err(err) => tracing::warn!(error = %err, "housekeeping failed"),
                }
            }
            _ = &mut shutdown => {
                tracing::info!(worker_id = %worker_id, "worker shutting down");
                break;
            }
        }
    }
    heartbeat_task.abort();
}

pub fn worker_state(
    pool: PgPool,
    config: &crate::config::Config,
    encryption_key: std::sync::Arc<crate::security::EncryptionKey>,
) -> AppState {
    AppState {
        pool,
        session_ttl_hours: config.session_ttl_hours,
        cookie_secure: config.cookie_secure,
        encryption_key,
        graph_tenant_id: config.graph_tenant_id.clone(),
        graph_client_id: config.graph_client_id.clone(),
        graph_authority: config.graph_authority.clone(),
        graph_base_url: DEFAULT_GRAPH_BASE.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_delay_uses_exponential_backoff_and_bounded_throttling() {
        assert_eq!(retry_delay_seconds(1, None), 2);
        assert_eq!(retry_delay_seconds(2, None), 4);
        assert_eq!(retry_delay_seconds(3, None), 8);
        assert_eq!(retry_delay_seconds(9, None), 256);
        assert_eq!(retry_delay_seconds(1, Some(30)), 30);
        assert_eq!(retry_delay_seconds(1, Some(600)), 60);
        assert_eq!(retry_delay_seconds(4, Some(3)), 16);
    }
}
