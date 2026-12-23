use serde_json::Value;
use uuid::Uuid;

pub async fn append(
    conn: &mut sqlx::PgConnection,
    actor_user_id: Option<Uuid>,
    action: &str,
    target_type: Option<&str>,
    target_id: Option<&str>,
    details: Option<&Value>,
) -> Result<Uuid, sqlx::Error> {
    append_with_actor_type(
        conn,
        actor_user_id,
        "user",
        None,
        action,
        target_type,
        target_id,
        details,
    )
    .await
}

pub async fn append_system(
    conn: &mut sqlx::PgConnection,
    action: &str,
    target_type: Option<&str>,
    target_id: Option<&str>,
    details: Option<&Value>,
) -> Result<Uuid, sqlx::Error> {
    append_with_actor_type(
        conn,
        None,
        "worker",
        Some("worker"),
        action,
        target_type,
        target_id,
        details,
    )
    .await
}

pub async fn append_anonymous(
    conn: &mut sqlx::PgConnection,
    action: &str,
    target_type: Option<&str>,
    target_id: Option<&str>,
    details: Option<&Value>,
) -> Result<Uuid, sqlx::Error> {
    append_with_actor_type(
        conn,
        None,
        "anonymous",
        Some("anonymous"),
        action,
        target_type,
        target_id,
        details,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn append_with_actor_type(
    conn: &mut sqlx::PgConnection,
    actor_user_id: Option<Uuid>,
    actor_type: &str,
    actor_label: Option<&str>,
    action: &str,
    target_type: Option<&str>,
    target_id: Option<&str>,
    details: Option<&Value>,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        INSERT INTO audit_logs (actor_user_id, actor_type, actor_label, action, target_type, target_id, details)
        VALUES ($1, $2, COALESCE($3, (SELECT email FROM users WHERE id = $1)), $4, $5, $6, $7)
        RETURNING id
        "#,
    )
    .bind(actor_user_id)
    .bind(actor_type)
    .bind(actor_label)
    .bind(action)
    .bind(target_type)
    .bind(target_id)
    .bind(details)
    .fetch_one(&mut *conn)
    .await
}
