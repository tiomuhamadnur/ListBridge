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
    sqlx::query_scalar(
        r#"
        INSERT INTO audit_logs (actor_user_id, action, target_type, target_id, details)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id
        "#,
    )
    .bind(actor_user_id)
    .bind(action)
    .bind(target_type)
    .bind(target_id)
    .bind(details)
    .fetch_one(&mut *conn)
    .await
}
