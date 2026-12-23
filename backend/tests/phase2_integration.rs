use listbridge::bootstrap;
use listbridge::db;
use listbridge::repositories::{audit, connections, rbac, settings, sync, users};
use listbridge::security::verify_password;
use secrecy::{ExposeSecret, SecretString};
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to an empty PostgreSQL database"]
async fn migrations_and_bootstrap_work_from_empty_database() {
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL is required");
    let database_url = SecretString::from(database_url);
    let pool = db::connect(&database_url).await.expect("connect database");
    db::migrate(&pool).await.expect("run migrations");

    let expected_tables = vec![
        "users",
        "roles",
        "permissions",
        "role_permissions",
        "user_roles",
        "sharepoint_connections",
        "sharepoint_column_mappings",
        "schema_mappings",
        "sync_schedules",
        "sync_states",
        "sync_jobs",
        "sync_runs",
        "sync_run_errors",
        "audit_logs",
        "app_settings",
        "notification_channels",
        "notification_events",
        "backup_records",
        "sessions",
        "login_attempts",
        "system_logs",
    ];
    let table_count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM information_schema.tables
        WHERE table_schema = 'public' AND table_name = ANY($1)
        "#,
    )
    .bind(&expected_tables)
    .fetch_one(&pool)
    .await
    .expect("count tables");
    assert_eq!(table_count, expected_tables.len() as i64);

    let suffix = Uuid::new_v4();
    let email = format!("bootstrap-{suffix}@example.test");
    let password = SecretString::from(format!("Valid-Pass-{suffix}-x9"));
    let mut transaction = pool.begin().await.expect("begin transaction");
    let result = bootstrap::superadmin(&mut transaction, &email, &password)
        .await
        .expect("bootstrap superadmin");
    transaction.commit().await.expect("commit bootstrap");

    let mut connection = pool.acquire().await.expect("acquire connection");
    let user = users::find_user_by_email(&mut connection, &email)
        .await
        .expect("find bootstrap user")
        .expect("bootstrap user exists");
    assert_eq!(user.id, result.user_id);
    assert_eq!(result.permission_count, rbac::PERMISSIONS.len() as i64);

    let password_hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_one(&mut *connection)
        .await
        .expect("read password hash");
    assert!(password_hash.starts_with("$argon2id$"));
    assert!(!password_hash.contains(password.expose_secret()));
    assert!(verify_password(&password, &password_hash));

    let role_count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM user_roles ur
        JOIN roles r ON r.id = ur.role_id
        WHERE ur.user_id = $1 AND r.name = 'superadmin'
        "#,
    )
    .bind(user.id)
    .fetch_one(&mut *connection)
    .await
    .expect("count superadmin roles");
    assert_eq!(role_count, 1);

    settings::set_setting(
        &mut connection,
        "phase2.test",
        &json!({"ok": true}),
        Some("phase 2 integration"),
        false,
    )
    .await
    .expect("set setting");
    let value = settings::get_setting(&mut connection, "phase2.test")
        .await
        .expect("get setting")
        .expect("setting exists");
    assert_eq!(value, json!({"ok": true}));

    let connection_id = connections::create(
        &mut connection,
        &connections::NewConnection {
            name: &format!("phase-2-{suffix}"),
            site_url: "https://example.sharepoint.com/sites/test",
            list_id: "00000000-0000-0000-0000-000000000001",
            tenant_id: Some("example"),
            client_id: "00000000-0000-0000-0000-000000000002",
        },
    )
    .await
    .expect("create connection");
    let state_id = sync::ensure_state(&mut connection, connection_id)
        .await
        .expect("ensure sync state");
    let state = sync::get_state(&mut connection, connection_id)
        .await
        .expect("get sync state")
        .expect("sync state exists");
    assert_eq!(state.id, state_id);
    assert_eq!(state.status, "idle");

    sync::enqueue_job(&mut connection, connection_id, "full", &json!({"phase": 2}))
        .await
        .expect("enqueue job");
    assert!(sync::job_count(&mut connection).await.expect("count jobs") >= 1);

    let audit_id = audit::append(
        &mut connection,
        Some(user.id),
        "integration.phase2",
        Some("test"),
        Some(&suffix.to_string()),
        None,
    )
    .await
    .expect("append audit");
    assert_ne!(audit_id, Uuid::nil());
}
