pub async fn record(
    conn: &mut sqlx::PgConnection,
    email_normalized: &str,
    ip_address: Option<&str>,
    succeeded: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        INSERT INTO login_attempts (email_normalized, ip_address, succeeded)
        VALUES ($1, $2, $3)
        "#,
    )
    .bind(email_normalized)
    .bind(ip_address)
    .bind(succeeded)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

pub async fn recent_failures(
    conn: &mut sqlx::PgConnection,
    email_normalized: &str,
    window_minutes: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM login_attempts
        WHERE email_normalized = $1
          AND succeeded = false
          AND attempted_at > now() - make_interval(mins => $2::int)
        "#,
    )
    .bind(email_normalized)
    .bind(window_minutes as i32)
    .fetch_one(&mut *conn)
    .await
}

pub async fn recent_failures_by_ip(
    conn: &mut sqlx::PgConnection,
    ip_address: &str,
    window_minutes: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM login_attempts
        WHERE ip_address = $1
          AND succeeded = false
          AND attempted_at > now() - make_interval(mins => $2::int)
        "#,
    )
    .bind(ip_address)
    .bind(window_minutes as i32)
    .fetch_one(&mut *conn)
    .await
}
