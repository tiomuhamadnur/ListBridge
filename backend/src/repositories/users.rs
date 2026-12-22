use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct UserRecord {
    pub id: Uuid,
    pub email: String,
    pub is_active: bool,
    pub is_system: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct UserAuthRecord {
    pub id: Uuid,
    pub email: String,
    pub password_hash: String,
    pub is_active: bool,
    pub is_system: bool,
}

pub async fn insert_user(
    conn: &mut sqlx::PgConnection,
    email: &str,
    password_hash: &str,
) -> Result<Uuid, sqlx::Error> {
    let email = email.trim().to_ascii_lowercase();
    sqlx::query_scalar(
        r#"
        INSERT INTO users (email, password_hash)
        VALUES ($1, $2)
        RETURNING id
        "#,
    )
    .bind(email)
    .bind(password_hash)
    .fetch_one(&mut *conn)
    .await
}

pub async fn find_user_by_email(
    conn: &mut sqlx::PgConnection,
    email: &str,
) -> Result<Option<UserRecord>, sqlx::Error> {
    sqlx::query_as::<_, UserRecord>(
        r#"
        SELECT id, email, is_active, is_system, created_at
        FROM users
        WHERE lower(email) = lower($1)
        "#,
    )
    .bind(email.trim())
    .fetch_optional(&mut *conn)
    .await
}

pub async fn assign_role(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    role_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        INSERT INTO user_roles (user_id, role_id)
        VALUES ($1, $2)
        ON CONFLICT (user_id, role_id) DO NOTHING
        "#,
    )
    .bind(user_id)
    .bind(role_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

pub async fn count_active_superadmins(conn: &mut sqlx::PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        SELECT count(DISTINCT u.id)
        FROM users u
        JOIN user_roles ur ON ur.user_id = u.id
        JOIN roles r ON r.id = ur.role_id
        WHERE r.name = 'superadmin' AND u.is_active = true
        "#,
    )
    .fetch_one(&mut *conn)
    .await
}

pub async fn find_auth_by_email(
    conn: &mut sqlx::PgConnection,
    email: &str,
) -> Result<Option<UserAuthRecord>, sqlx::Error> {
    sqlx::query_as::<_, UserAuthRecord>(
        r#"
        SELECT id, email, password_hash, is_active, is_system
        FROM users
        WHERE lower(email) = lower($1)
        "#,
    )
    .bind(email.trim())
    .fetch_optional(&mut *conn)
    .await
}

pub async fn find_by_id(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
) -> Result<Option<UserRecord>, sqlx::Error> {
    sqlx::query_as::<_, UserRecord>(
        r#"
        SELECT id, email, is_active, is_system, created_at
        FROM users
        WHERE id = $1
        "#,
    )
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await
}

pub async fn list_users(conn: &mut sqlx::PgConnection) -> Result<Vec<UserRecord>, sqlx::Error> {
    sqlx::query_as::<_, UserRecord>(
        r#"
        SELECT id, email, is_active, is_system, created_at
        FROM users
        ORDER BY created_at, email
        "#,
    )
    .fetch_all(&mut *conn)
    .await
}

pub async fn set_active(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_active: bool,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query("UPDATE users SET is_active = $2 WHERE id = $1 AND is_system = false")
        .bind(user_id)
        .bind(is_active)
        .execute(&mut *conn)
        .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn user_role_ids(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT role_id FROM user_roles WHERE user_id = $1 ORDER BY role_id")
        .bind(user_id)
        .fetch_all(&mut *conn)
        .await
}

pub async fn remove_role(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    role_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query("DELETE FROM user_roles WHERE user_id = $1 AND role_id = $2")
        .bind(user_id)
        .bind(role_id)
        .execute(&mut *conn)
        .await?;
    Ok(result.rows_affected() == 1)
}
