use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct SyncState {
    pub id: Uuid,
    pub connection_id: Uuid,
    pub delta_link: Option<String>,
    pub last_cursor: Option<String>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub delta_supported: Option<bool>,
    pub status: String,
    pub consecutive_failures: i32,
}

pub async fn ensure_state(
    conn: &mut sqlx::PgConnection,
    connection_id: Uuid,
) -> Result<Uuid, sqlx::Error> {
    let existing: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM sync_states WHERE connection_id = $1")
            .bind(connection_id)
            .fetch_optional(&mut *conn)
            .await?;
    if let Some(id) = existing {
        return Ok(id);
    }

    sqlx::query_scalar(
        r#"
        INSERT INTO sync_states (connection_id)
        VALUES ($1)
        ON CONFLICT (connection_id) DO UPDATE SET connection_id = EXCLUDED.connection_id
        RETURNING id
        "#,
    )
    .bind(connection_id)
    .fetch_one(&mut *conn)
    .await
}

pub async fn get_state(
    conn: &mut sqlx::PgConnection,
    connection_id: Uuid,
) -> Result<Option<SyncState>, sqlx::Error> {
    sqlx::query_as::<_, SyncState>(
        r#"
        SELECT id, connection_id, delta_link, last_cursor, last_success_at, delta_supported, status, consecutive_failures
        FROM sync_states
        WHERE connection_id = $1
        "#,
    )
    .bind(connection_id)
    .fetch_optional(&mut *conn)
    .await
}

pub async fn update_state(
    conn: &mut sqlx::PgConnection,
    connection_id: Uuid,
    status: &str,
    delta_link: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        UPDATE sync_states
        SET status = $1,
            delta_link = CASE WHEN $1 = 'success' THEN $2 ELSE delta_link END,
            last_success_at = CASE WHEN $1 = 'success' THEN now() ELSE last_success_at END,
            consecutive_failures = CASE WHEN $1 = 'success' THEN 0 ELSE consecutive_failures + 1 END
        WHERE connection_id = $3
        "#,
    )
    .bind(status)
    .bind(delta_link)
    .bind(connection_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

pub async fn enqueue_job(
    conn: &mut sqlx::PgConnection,
    connection_id: Uuid,
    job_type: &str,
    payload: &Value,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        INSERT INTO sync_jobs (connection_id, job_type, payload)
        VALUES ($1, $2, $3)
        RETURNING id
        "#,
    )
    .bind(connection_id)
    .bind(job_type)
    .bind(payload)
    .fetch_one(&mut *conn)
    .await
}

pub async fn job_count(conn: &mut sqlx::PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM sync_jobs")
        .fetch_one(&mut *conn)
        .await
}
