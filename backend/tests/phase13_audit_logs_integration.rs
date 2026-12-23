use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::Request;
use axum::http::StatusCode;
use axum::http::header::{CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::response::Response;
use listbridge::bootstrap;
use listbridge::db;
use listbridge::health;
use listbridge::repositories::audit;
use listbridge::security::EncryptionKey;
use secrecy::SecretString;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "Phase13-Pass-9xY2!";
const KEY_HEX: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

async fn setup_app() -> (Router, PgPool, String) {
    let database_url =
        SecretString::from(std::env::var("DATABASE_URL").expect("DATABASE_URL is required"));
    let pool = db::connect(&database_url).await.expect("connect database");
    db::migrate(&pool).await.expect("run migrations");
    let suffix = Uuid::new_v4();
    let email = format!("phase13-super-{suffix}@example.test");
    let password = SecretString::from(PASSWORD.to_string());
    let mut transaction = pool.begin().await.expect("begin transaction");
    bootstrap::superadmin(&mut transaction, &email, &password)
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
        key,
        None,
        None,
        "https://login.microsoftonline.com".to_string(),
    );
    (app, pool, email)
}

async fn body_bytes(response: Response) -> Bytes {
    to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read body")
}

async fn body_json(response: Response) -> Value {
    serde_json::from_slice(&body_bytes(response).await).expect("parse json body")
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
        Some(json!({"email": email, "password": PASSWORD})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let token = response
        .headers()
        .get(SET_COOKIE)
        .and_then(|value| value.to_str().ok())
        .expect("session cookie")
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
async fn audit_and_technical_logs_are_split_filterable_and_detailed() {
    let (app, pool, email) = setup_app().await;
    let (cookie, csrf) = login(&app, &email).await;

    let unauthenticated = request(&app, "GET", "/api/audit/logs", None, None, None).await;
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);

    let user_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(&email)
        .fetch_one(&pool)
        .await
        .expect("user id");
    let mut conn = pool.acquire().await.expect("acquire");
    let user_log_id = audit::append(
        &mut conn,
        Some(user_id),
        "phase13.user_action",
        Some("connection"),
        Some("target-1"),
        Some(&json!({"note": "user activity"})),
    )
    .await
    .expect("append user audit");
    audit::append_system(
        &mut conn,
        "phase13.system_action",
        Some("system"),
        Some("system-1"),
        Some(&json!({"worker": "w1"})),
    )
    .await
    .expect("append system audit");
    audit::append_anonymous(
        &mut conn,
        "auth.phase13_failed",
        Some("user_email"),
        Some("nobody@example.test"),
        None,
    )
    .await
    .expect("append anonymous audit");
    drop(conn);

    let technical_id: Uuid = sqlx::query_scalar(
        "INSERT INTO system_logs (level, source, component, message, fields) VALUES ('error', 'worker', 'phase13.component', 'phase13 boom message', '{\"connection_id\":\"abc\"}'::jsonb) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert technical log");
    sqlx::query(
        "INSERT INTO system_logs (created_at, level, source, component, message) VALUES (now(), 'warn', 'web', 'phase13.warn', 'warn one'), (now() - interval '1 second', 'warn', 'web', 'phase13.warn', 'warn two')",
    )
    .execute(&pool)
    .await
    .expect("insert paginated technical logs");

    let user_logs = request(
        &app,
        "GET",
        "/api/audit/logs?scope=user&action=phase13.user_action",
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    assert_eq!(user_logs.status(), StatusCode::OK);
    let user_logs = body_json(user_logs).await;
    let items = user_logs["items"].as_array().expect("items");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["kind"], "audit");
    assert_eq!(items[0]["scope"], "user");
    assert_eq!(items[0]["actor"], email);
    assert_eq!(items[0]["target_id"], "target-1");
    let detail = request(
        &app,
        "GET",
        &format!("/api/audit/logs/audit/{user_log_id}"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    assert_eq!(detail.status(), StatusCode::OK);
    let detail = body_json(detail).await;
    assert_eq!(detail["details"]["note"], "user activity");

    let security_logs = request(
        &app,
        "GET",
        "/api/audit/logs?scope=security&action=auth.phase13_failed",
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    assert_eq!(security_logs.status(), StatusCode::OK);
    let security_logs = body_json(security_logs).await;
    assert_eq!(
        security_logs["items"].as_array().expect("security").len(),
        1
    );
    assert_eq!(security_logs["items"][0]["actor"], "anonymous");

    let system_audit = request(
        &app,
        "GET",
        "/api/audit/logs?scope=system&source=audit&action=phase13.system_action",
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    assert_eq!(system_audit.status(), StatusCode::OK);
    let system_audit = body_json(system_audit).await;
    assert_eq!(
        system_audit["items"]
            .as_array()
            .expect("system audit")
            .len(),
        1
    );
    assert_eq!(system_audit["items"][0]["actor"], "worker");

    let technical = request(
        &app,
        "GET",
        "/api/audit/logs?scope=system&source=technical&q=phase13%20boom",
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    assert_eq!(technical.status(), StatusCode::OK);
    let technical = body_json(technical).await;
    let technical_items = technical["items"].as_array().expect("technical");
    assert_eq!(technical_items.len(), 1);
    assert_eq!(technical_items[0]["kind"], "technical");
    assert_eq!(technical_items[0]["source"], "worker");
    assert_eq!(technical_items[0]["level"], "error");
    let technical_detail = request(
        &app,
        "GET",
        &format!("/api/audit/logs/technical/{technical_id}"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    assert_eq!(technical_detail.status(), StatusCode::OK);
    let technical_detail = body_json(technical_detail).await;
    assert_eq!(technical_detail["fields"]["connection_id"], "abc");

    let page_one = request(
        &app,
        "GET",
        "/api/audit/logs?scope=system&source=technical&level=warn&limit=1",
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    assert_eq!(page_one.status(), StatusCode::OK);
    let page_one = body_json(page_one).await;
    assert_eq!(page_one["items"].as_array().expect("page one").len(), 1);
    assert!(page_one["next_cursor"].is_string());
    let cursor = page_one["next_cursor"].as_str().expect("cursor");
    let encoded_cursor = cursor
        .replace(':', "%3A")
        .replace('+', "%2B")
        .replace('|', "%7C");
    let page_two = request(
        &app,
        "GET",
        &format!(
            "/api/audit/logs?scope=system&source=technical&level=warn&limit=1&cursor={encoded_cursor}"
        ),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    assert_eq!(page_two.status(), StatusCode::OK);
    let page_two = body_json(page_two).await;
    assert_eq!(page_two["items"].as_array().expect("page two").len(), 1);
    assert_ne!(page_one["items"][0]["id"], page_two["items"][0]["id"]);

    let invalid_cursor = request(
        &app,
        "GET",
        "/api/audit/logs?cursor=not-a-cursor",
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    assert_eq!(invalid_cursor.status(), StatusCode::BAD_REQUEST);
    let invalid_correlation = request(
        &app,
        "GET",
        "/api/audit/logs?correlation_id=nope",
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    assert_eq!(invalid_correlation.status(), StatusCode::BAD_REQUEST);
    let missing = request(
        &app,
        "GET",
        &format!("/api/audit/logs/technical/{}", Uuid::new_v4()),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}
