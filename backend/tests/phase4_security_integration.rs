use axum::Router;
use axum::body::Body;
use axum::http::Request;
use axum::http::StatusCode;
use axum::http::header::{ACCESS_CONTROL_ALLOW_ORIGIN, ORIGIN};
use axum::response::Response;
use listbridge::db;
use listbridge::health;
use listbridge::repositories::connections;
use listbridge::security::{
    EncryptionKey, decrypt_credential, encrypt_credential, validate_sharepoint_url,
};
use secrecy::{ExposeSecret, SecretString};
use sqlx::PgPool;
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;
const KEY_HEX: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const PLAINTEXT: &str = "phase4-client-secret-9fY2!abC";
struct TestContext {
    app: Router,
    pool: PgPool,
    key: Arc<EncryptionKey>,
}
async fn setup() -> TestContext {
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL is required");
    let database_url = SecretString::from(database_url);
    let pool = db::connect(&database_url).await.expect("connect database");
    db::migrate(&pool).await.expect("run migrations");
    let key = Arc::new(
        EncryptionKey::from_secret(&SecretString::from(KEY_HEX.to_string()), "v1")
            .expect("test encryption key"),
    );
    let app = health::routes(
        pool.clone(),
        std::path::PathBuf::from("frontend/dist"),
        12,
        false,
        vec!["http://localhost:8080".to_string()],
        Arc::clone(&key),
        None,
        None,
        "https://login.microsoftonline.com".to_string(),
    );
    TestContext { app, pool, key }
}
async fn preflight(app: &Router, origin: &str) -> Response {
    let request = Request::builder()
        .method("OPTIONS")
        .uri("/api/auth/login")
        .header(ORIGIN, origin)
        .header("access-control-request-method", "POST")
        .header(
            "access-control-request-headers",
            "content-type,x-csrf-token",
        )
        .body(Body::empty())
        .expect("build preflight request");
    app.clone()
        .oneshot(request)
        .await
        .expect("preflight response")
}
#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn credentials_are_encrypted_at_rest_and_decryptable() {
    let context = setup().await;
    let mut conn = context.pool.acquire().await.expect("acquire connection");
    let suffix = Uuid::new_v4();
    let plaintext = SecretString::from(PLAINTEXT.to_string());
    let encrypted = encrypt_credential(&plaintext, &context.key).expect("encrypt credential");
    let name = format!("phase4-{suffix}");
    let site_url = "https://contoso.sharepoint.com/sites/Ops/Lists/Items".to_string();
    let list_id = format!("list-{suffix}");
    let tenant_id = format!("tenant-{suffix}");
    let client_id = format!("client-{suffix}");
    let new = connections::NewConnection {
        name: &name,
        site_url: &site_url,
        list_id: &list_id,
        tenant_id: Some(&tenant_id),
        client_id: &client_id,
    };
    let id = connections::create_with_credential(&mut conn, &new, &encrypted)
        .await
        .expect("create connection");
    let stored = connections::load_credential(&mut conn, id)
        .await
        .expect("load credential")
        .expect("credential exists");
    let decrypted = decrypt_credential(&stored, &context.key).expect("decrypt credential");
    assert_eq!(decrypted.expose_secret(), plaintext.expose_secret());
    let raw: (Vec<u8>, Vec<u8>, Vec<u8>, String) = sqlx::query_as(        r#"        SELECT credential_ciphertext, credential_nonce, credential_tag, key_version        FROM sharepoint_connections        WHERE id = $1        "#,    )    .bind(id)    .fetch_one(&mut *conn)    .await    .expect("read raw credential columns");
    let mut blob = Vec::new();
    blob.extend_from_slice(&raw.0);
    blob.extend_from_slice(&raw.1);
    blob.extend_from_slice(&raw.2);
    assert!(!String::from_utf8_lossy(&blob).contains(PLAINTEXT));
    assert_eq!(raw.3, "v1");
    sqlx::query("DELETE FROM sharepoint_connections WHERE id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await
        .expect("delete connection");
}
#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn cors_allows_only_configured_origin() {
    let context = setup().await;
    let allowed = preflight(&context.app, "http://localhost:8080").await;
    assert_eq!(allowed.status(), StatusCode::OK);
    assert_eq!(
        allowed
            .headers()
            .get(ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|value| value.to_str().ok()),
        Some("http://localhost:8080")
    );
    let denied = preflight(&context.app, "https://evil.example.test").await;
    assert!(!denied.headers().contains_key(ACCESS_CONTROL_ALLOW_ORIGIN));
}
#[test]
fn sharepoint_url_validation_rejects_non_microsoft_and_non_https_hosts() {
    assert!(
        validate_sharepoint_url("https://contoso.sharepoint.com/sites/Ops/Lists/Items").is_ok()
    );
    assert!(validate_sharepoint_url("http://contoso.sharepoint.com/sites/Ops").is_err());
    assert!(validate_sharepoint_url("https://localhost/sites/Ops").is_err());
    assert!(validate_sharepoint_url("https://contoso.sharepoint.com:8443/sites/Ops").is_err());
}
