use serde_json::Value;

pub async fn get_setting(
    conn: &mut sqlx::PgConnection,
    key: &str,
) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
        .bind(key)
        .fetch_optional(&mut *conn)
        .await
}

pub async fn set_setting(
    conn: &mut sqlx::PgConnection,
    key: &str,
    value: &Value,
    description: Option<&str>,
    is_sensitive: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        INSERT INTO app_settings (key, value, description, is_sensitive)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT (key) DO UPDATE
        SET value = EXCLUDED.value,
            description = EXCLUDED.description,
            is_sensitive = EXCLUDED.is_sensitive,
            updated_at = now()
        "#,
    )
    .bind(key)
    .bind(value)
    .bind(description)
    .bind(is_sensitive)
    .execute(&mut *conn)
    .await?;
    Ok(())
}
