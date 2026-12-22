use chrono::{DateTime, Duration, Utc};
use sha2::{Digest, Sha256};
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Clone, FromRow)]
pub struct SessionRecord {
    pub id: Uuid,
    pub user_id: Uuid,
    pub csrf_token: String,
    pub expires_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

pub fn hash_token(token: &str) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hasher.finalize().to_vec()
}

pub async fn create_session(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    token: &str,
    csrf_token: &str,
    ttl_hours: i64,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
) -> Result<SessionRecord, sqlx::Error> {
    let token_hash = hash_token(token);
    let expires_at = Utc::now() + Duration::hours(ttl_hours);
    sqlx::query_as::<_, SessionRecord>(
        r#"
        INSERT INTO sessions (user_id, token_hash, csrf_token, expires_at, ip_address, user_agent)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING id, user_id, csrf_token, expires_at, revoked_at
        "#,
    )
    .bind(user_id)
    .bind(token_hash)
    .bind(csrf_token)
    .bind(expires_at)
    .bind(ip_address)
    .bind(user_agent)
    .fetch_one(&mut *conn)
    .await
}

pub async fn find_active_by_token(
    conn: &mut sqlx::PgConnection,
    token: &str,
) -> Result<Option<SessionRecord>, sqlx::Error> {
    let token_hash = hash_token(token);
    sqlx::query_as::<_, SessionRecord>(
        r#"
        SELECT id, user_id, csrf_token, expires_at, revoked_at
        FROM sessions
        WHERE token_hash = $1
          AND revoked_at IS NULL
          AND expires_at > now()
        "#,
    )
    .bind(token_hash)
    .fetch_optional(&mut *conn)
    .await
}

pub async fn touch(conn: &mut sqlx::PgConnection, session_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE sessions SET last_seen_at = now() WHERE id = $1")
        .bind(session_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

pub async fn revoke(conn: &mut sqlx::PgConnection, session_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL")
        .bind(session_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

pub async fn revoke_by_token(
    conn: &mut sqlx::PgConnection,
    token: &str,
) -> Result<(), sqlx::Error> {
    let token_hash = hash_token(token);
    sqlx::query(
        "UPDATE sessions SET revoked_at = now() WHERE token_hash = $1 AND revoked_at IS NULL",
    )
    .bind(token_hash)
    .execute(&mut *conn)
    .await?;
    Ok(())
}
