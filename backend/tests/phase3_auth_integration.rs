use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::header::{CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::http::{Request, StatusCode};
use axum::response::Response;
use listbridge::bootstrap;
use listbridge::db;
use listbridge::health;
use listbridge::repositories::{rbac, users};
use listbridge::security::{EncryptionKey, hash_password};
use secrecy::SecretString;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;
const PASSWORD: &str = "Integration-Pass-9xY2";
const KEY_HEX: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
struct TestContext {
    app: Router,
    pool: PgPool,
    super_email: String,
    limited_email: String,
    role_id: Uuid,
}
async fn setup() -> TestContext {
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL is required");
    let database_url = SecretString::from(database_url);
    let pool = db::connect(&database_url).await.expect("connect database");
    db::migrate(&pool).await.expect("run migrations");
    let suffix = Uuid::new_v4();
    let super_email = format!("phase3-super-{suffix}@example.test");
    let limited_email = format!("phase3-limited-{suffix}@example.test");
    let password = SecretString::from(PASSWORD.to_string());
    let mut transaction = pool.begin().await.expect("begin transaction");
    bootstrap::superadmin(&mut transaction, &super_email, &password)
        .await
        .expect("bootstrap superadmin");
    transaction.commit().await.expect("commit bootstrap");
    let mut conn = pool.acquire().await.expect("acquire connection");
    let password_hash = hash_password(&password).expect("hash password");
    let limited_id = users::insert_user(&mut conn, &limited_email, &password_hash)
        .await
        .expect("create limited user");
    let role_id = rbac::insert_role(
        &mut conn,
        &format!("limited-{suffix}"),
        Some("phase 3 integration role"),
    )
    .await
    .expect("create limited role");
    let permissions = vec!["dashboard.read".to_string()];
    rbac::replace_role_permissions(&mut conn, role_id, &permissions)
        .await
        .expect("assign limited permissions");
    users::assign_role(&mut conn, limited_id, role_id)
        .await
        .expect("assign limited role");
    drop(conn);
    let key = EncryptionKey::from_secret(&SecretString::from(KEY_HEX.to_string()), "v1")
        .expect("test encryption key");
    let app = health::routes(
        pool.clone(),
        std::path::PathBuf::from("frontend/dist"),
        12,
        false,
        vec!["http://localhost:8080".to_string()],
        Arc::new(key),
        None,
        None,
        "https://login.microsoftonline.com".to_string(),
    );
    TestContext {
        app,
        pool,
        super_email,
        limited_email,
        role_id,
    }
}
async fn body_json(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read body");
    serde_json::from_slice(&bytes).expect("parse json body")
}
async fn request(
    app: &Router,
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
    let body = body
        .map(|value| Body::from(value.to_string()))
        .unwrap_or_else(Body::empty);
    app.clone()
        .oneshot(builder.body(body).expect("build request"))
        .await
        .expect("response")
}
async fn login(app: &Router, email: &str) -> (String, String) {
    let response = request(
        app,
        "POST",
        "/api/auth/login",
        None,
        None,
        Some(json!({"email":email,"password":PASSWORD})),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "login failed for {email}"
    );
    let set_cookie = response
        .headers()
        .get(SET_COOKIE)
        .expect("session cookie is set")
        .to_str()
        .expect("cookie string");
    let token = set_cookie
        .split(';')
        .next()
        .expect("cookie pair")
        .split_once('=')
        .expect("cookie key value")
        .1
        .to_string();
    let cookie = format!("lb_session={token}");
    let me = request(app, "GET", "/api/auth/me", Some(&cookie), None, None).await;
    assert_eq!(me.status(), StatusCode::OK);
    let me = body_json(me).await;
    let csrf = me["csrf_token"].as_str().expect("csrf token").to_string();
    (cookie, csrf)
}
#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn superadmin_can_access_admin_endpoints_and_writes_are_audited() {
    let context = setup().await;
    let (cookie, csrf) = login(&context.app, &context.super_email).await;
    let users = request(
        &context.app,
        "GET",
        "/api/admin/users",
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(users.status(), StatusCode::OK);
    let no_csrf = request(
        &context.app,
        "POST",
        "/api/admin/roles",
        Some(&cookie),
        None,
        Some(json!({"name":"phase3-no-csrf"})),
    )
    .await;
    assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);
    let role_name = format!("phase3_admin_{}", Uuid::new_v4().simple());
    let created = request(
        &context.app,
        "POST",
        "/api/admin/roles",
        Some(&cookie),
        Some(&csrf),
        Some(json!({"name":role_name})),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = body_json(created).await;
    let role_id: Uuid = created["id"]
        .as_str()
        .expect("role id")
        .parse()
        .expect("uuid");
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'roles.created' AND target_id = $1",
    )
    .bind(role_id.to_string())
    .fetch_one(&context.pool)
    .await
    .expect("count audit");
    assert_eq!(audit_count, 1);
    let permissions = request(
        &context.app,
        "GET",
        "/api/admin/permissions",
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(permissions.status(), StatusCode::OK);
    let permissions = body_json(permissions).await;
    assert!(permissions.as_array().expect("permissions array").len() >= rbac::PERMISSIONS.len());
}
#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn user_without_permission_is_denied_direct_api() {
    let context = setup().await;
    let (cookie, csrf) = login(&context.app, &context.limited_email).await;
    let me = request(
        &context.app,
        "GET",
        "/api/auth/me",
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(me.status(), StatusCode::OK);
    let me = body_json(me).await;
    assert_eq!(me["permissions"], json!(["dashboard.read"]));
    assert_eq!(me["is_superadmin"], false);
    let users = request(
        &context.app,
        "GET",
        "/api/admin/users",
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(users.status(), StatusCode::FORBIDDEN);
    let ping = request(
        &context.app,
        "GET",
        "/api/admin/ping",
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(ping.status(), StatusCode::FORBIDDEN);
    let create_role = request(
        &context.app,
        "POST",
        "/api/admin/roles",
        Some(&cookie),
        Some(&csrf),
        Some(json!({"name":"phase3-denied"})),
    )
    .await;
    assert_eq!(create_role.status(), StatusCode::FORBIDDEN);
}
#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn unauthenticated_admin_requests_are_rejected() {
    let context = setup().await;
    assert_eq!(
        request(&context.app, "GET", "/api/admin/users", None, None, None)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        request(
            &context.app,
            "POST",
            &format!("/api/admin/users/{}/roles", Uuid::new_v4()),
            None,
            None,
            Some(json!({"role_id":context.role_id})),
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        request(&context.app, "GET", "/api/auth/me", None, None, None)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
}
