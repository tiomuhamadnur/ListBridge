use std::path::PathBuf;
use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::header::{CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::http::{Request, StatusCode};
use axum::response::Response;
use listbridge::backup;
use listbridge::bootstrap;
use listbridge::db;
use listbridge::health;
use listbridge::repositories::connections;
use listbridge::security::{EncryptionKey, decrypt_credential, encrypt_credential};
use percent_encoding::percent_decode_str;
use secrecy::{ExposeSecret, SecretString};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::AssertSqlSafe;
use tower::ServiceExt;
use url::Url;
use uuid::Uuid;

const KEY_HEX: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const PASSWORD: &str = "Phase12-Pass-9xY2!";
const GRAPH_PASSWORD: &str = "Restore-Graph-Pass-9x";

async fn body_json(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read response body");
    serde_json::from_slice(&bytes).expect("parse response JSON")
}

async fn request(
    app: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
    body: Option<Value>,
) -> Response {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        builder = builder.header(COOKIE, cookie);
    }
    if let Some(csrf) = csrf {
        builder = builder.header("x-csrf-token", csrf);
    }
    if body.is_some() {
        builder = builder.header(CONTENT_TYPE, "application/json");
    }
    app.clone()
        .oneshot(
            builder
                .body(
                    body.map(|value| Body::from(value.to_string()))
                        .unwrap_or_else(Body::empty),
                )
                .expect("build request"),
        )
        .await
        .expect("send request")
}

async fn postgres_command(tool: &str) -> bool {
    tokio::process::Command::new(tool)
        .arg("--version")
        .output()
        .await
        .map(|output| output.status.success())
        .unwrap_or(false)
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and PostgreSQL client tools"]
async fn backup_checksum_and_restore_to_separate_database_with_same_key() {
    assert!(
        postgres_command("pg_dump").await,
        "pg_dump must be installed"
    );
    assert!(
        postgres_command("pg_restore").await,
        "pg_restore must be installed"
    );
    let database_url =
        SecretString::from(std::env::var("DATABASE_URL").expect("DATABASE_URL is required"));
    let pool = db::connect(&database_url).await.expect("connect database");
    db::migrate(&pool).await.expect("run migrations");
    let suffix = Uuid::new_v4();
    let email = format!("phase12-super-{suffix}@example.test");
    let password = SecretString::from(PASSWORD.to_string());
    let mut transaction = pool.begin().await.expect("begin transaction");
    let bootstrap = bootstrap::superadmin(&mut transaction, &email, &password)
        .await
        .expect("bootstrap superadmin");
    transaction.commit().await.expect("commit bootstrap");
    let key = Arc::new(
        EncryptionKey::from_secret(&SecretString::from(KEY_HEX.to_string()), "v1")
            .expect("test encryption key"),
    );
    let app = health::routes(
        pool.clone(),
        PathBuf::from("frontend/dist"),
        12,
        false,
        vec!["http://localhost:8080".to_string()],
        Arc::clone(&key),
        None,
        None,
        "https://login.microsoftonline.com".to_string(),
    );

    let credential = SecretString::from(
        serde_json::json!({
            "kind": "ropc_v1",
            "username": "restore@example.test",
            "password": GRAPH_PASSWORD,
        })
        .to_string(),
    );
    let encrypted = encrypt_credential(&credential, &key).expect("encrypt credential");
    let connection_name = format!("phase12-{suffix}");
    let mut conn = pool.acquire().await.expect("acquire");
    let connection_id = connections::create_with_credential(
        &mut conn,
        &connections::NewConnection {
            name: &connection_name,
            site_url: "https://contoso.sharepoint.com/sites/Ops",
            list_id: "Items",
            tenant_id: Some("fixture-tenant"),
            client_id: "fixture-client",
        },
        &encrypted,
    )
    .await
    .expect("create connection");
    let table = format!("sp_phase12_{}", suffix.simple());
    sqlx::raw_sql(AssertSqlSafe(format!(
        "CREATE TABLE \"{table}\" (sharepoint_item_id text PRIMARY KEY, title text); INSERT INTO \"{table}\" VALUES ('item-1', 'restored row')"
    )))
    .execute(&mut *conn)
    .await
    .expect("create target table");
    sqlx::query(
        r#"
        INSERT INTO schema_mappings (
            connection_id, target_schema, target_table, source_identity_field, version, last_validated_at, metadata_column_count
        )
        VALUES ($1, 'public', $2, 'sharepoint_item_id', 1, now(), 1)
        "#,
    )
    .bind(connection_id)
    .bind(&table)
    .execute(&mut *conn)
    .await
    .expect("create schema mapping");
    drop(conn);

    let backup_dir = PathBuf::from("/tmp").join(format!("lb-phase12-{suffix}"));
    unsafe { std::env::set_var("LISTBRIDGE_BACKUP_DIR", &backup_dir) };
    let summary = backup::create_backup(
        &pool,
        &backup_dir,
        database_url.expose_secret(),
        Some(bootstrap.user_id),
    )
    .await
    .expect("create backup");
    assert_eq!(summary.status, "completed");
    assert!(summary.size_bytes.unwrap_or(0) > 0);
    let checksum = summary.checksum_sha256.clone().expect("checksum");
    let contents = tokio::fs::read(backup_dir.join(&summary.file_name))
        .await
        .expect("read backup");
    let actual = format!("{:x}", Sha256::digest(&contents));
    assert_eq!(actual, checksum);

    let denied = request(
        &app,
        "GET",
        &format!("/api/backups/{}/download", summary.id),
        None,
        None,
        None,
    )
    .await;
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);

    let login = request(
        &app,
        "POST",
        "/api/auth/login",
        None,
        None,
        Some(json!({"email": email, "password": PASSWORD})),
    )
    .await;
    assert_eq!(login.status(), StatusCode::OK);
    let cookie = login
        .headers()
        .get(SET_COOKIE)
        .and_then(|value| value.to_str().ok())
        .expect("session cookie")
        .split(';')
        .next()
        .expect("cookie pair")
        .to_string();
    let no_csrf = request(&app, "POST", "/api/backups", Some(&cookie), None, None).await;
    assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);
    let backup_list = request(&app, "GET", "/api/backups", Some(&cookie), None, None).await;
    assert_eq!(backup_list.status(), StatusCode::OK);
    assert!(body_json(backup_list).await.as_array().is_some());
    let downloaded = request(
        &app,
        "GET",
        &format!("/api/backups/{}/download", summary.id),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(downloaded.status(), StatusCode::OK);
    assert_eq!(
        downloaded
            .headers()
            .get("x-checksum-sha256")
            .and_then(|value| value.to_str().ok()),
        Some(checksum.as_str())
    );
    let downloaded_body = to_bytes(downloaded.into_body(), usize::MAX)
        .await
        .expect("read downloaded backup");
    assert_eq!(format!("{:x}", Sha256::digest(&downloaded_body)), checksum);

    let mut corrupted = contents.clone();
    corrupted[0] ^= 0xff;
    tokio::fs::write(backup_dir.join(&summary.file_name), corrupted)
        .await
        .expect("corrupt backup for negative test");
    let corrupt = request(
        &app,
        "GET",
        &format!("/api/backups/{}/download", summary.id),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(corrupt.status(), StatusCode::CONFLICT);
    assert_eq!(
        body_json(corrupt).await["error"],
        "backup_checksum_mismatch"
    );
    tokio::fs::write(backup_dir.join(&summary.file_name), &contents)
        .await
        .expect("restore backup bytes");

    let mut source_url = Url::parse(database_url.expose_secret()).expect("database url");
    let restore_name = format!("it_restore_{}", suffix.simple());
    let mut maintenance_url = source_url.clone();
    maintenance_url.set_path("/postgres");
    let maintenance = db::connect(&SecretString::from(maintenance_url.to_string()))
        .await
        .expect("connect maintenance database");
    sqlx::query(AssertSqlSafe(format!("CREATE DATABASE \"{restore_name}\"")))
        .execute(&maintenance)
        .await
        .expect("create restore database");

    let mut restore = tokio::process::Command::new("pg_restore");
    restore
        .arg("--no-owner")
        .arg("--no-privileges")
        .arg("--dbname")
        .arg(&restore_name)
        .arg("--host")
        .arg(source_url.host_str().expect("host"))
        .arg("--port")
        .arg(source_url.port().unwrap_or(5432).to_string())
        .arg("--username")
        .arg(
            percent_decode_str(source_url.username())
                .decode_utf8()
                .expect("decode db username")
                .as_ref(),
        )
        .arg(backup_dir.join(&summary.file_name));
    if let Some(password) = source_url.password() {
        restore.env(
            "PGPASSWORD",
            percent_decode_str(password)
                .decode_utf8()
                .expect("decode db password")
                .as_ref(),
        );
    }
    if let Some((_, sslmode)) = source_url.query_pairs().find(|(key, _)| key == "sslmode") {
        restore.env("PGSSLMODE", sslmode.as_ref());
    }
    let restore_output = restore.output().await.expect("run pg_restore");
    assert!(
        restore_output.status.success(),
        "pg_restore failed: {}",
        String::from_utf8_lossy(&restore_output.stderr)
    );

    source_url.set_path(&format!("/{restore_name}"));
    let restored = db::connect(&SecretString::from(source_url.to_string()))
        .await
        .expect("connect restored database");
    let mut restored_conn = restored.acquire().await.expect("acquire restored");
    let restored_credential = connections::load_credential(&mut restored_conn, connection_id)
        .await
        .expect("load restored credential")
        .expect("credential exists after restore");
    let decrypted = decrypt_credential(&restored_credential, &key).expect("decrypt restored");
    assert_eq!(decrypted.expose_secret(), credential.expose_secret());
    let restored_rows: i64 =
        sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM \"{table}\"")))
            .fetch_one(&mut *restored_conn)
            .await
            .expect("query restored target table");
    assert_eq!(restored_rows, 1);
    let mapping_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM schema_mappings WHERE connection_id = $1")
            .bind(connection_id)
            .fetch_one(&mut *restored_conn)
            .await
            .expect("query restored mapping");
    assert_eq!(mapping_count, 1);
    drop(restored_conn);
    restored.close().await;

    sqlx::query(AssertSqlSafe(format!(
        "DROP DATABASE \"{restore_name}\" WITH (FORCE)"
    )))
    .execute(&maintenance)
    .await
    .expect("drop restore database");
    maintenance.close().await;
    tokio::fs::remove_dir_all(&backup_dir)
        .await
        .expect("remove backup directory");
}
