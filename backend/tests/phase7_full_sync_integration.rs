use axum::Json;
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::Query;
use axum::http::Request;
use axum::http::StatusCode;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::response::Response;
use axum::routing::{get, post};
use listbridge::bootstrap;
use listbridge::db;
use listbridge::health;
use listbridge::security::EncryptionKey;
use secrecy::SecretString;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "Integration-Pass-9xY2";
const FIXTURE_PASSWORD: &str = "Fixture-Graph-Pass!9x";
const KEY_HEX: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const SITE_URL: &str = "https://contoso.sharepoint.com/sites/Ops";

struct SyncFixture {
    addr: SocketAddr,
    pages: Arc<Mutex<Vec<Vec<Value>>>>,
}

fn column(name: &str, column_type: &str) -> Value {
    let mut value = json!({
        "name": name,
        "displayName": name,
        "readOnly": false,
        "hidden": false
    });
    value[column_type] = json!({});
    value
}

fn item(id: &str, title: &str, count: Value, active: bool, score: Value) -> Value {
    json!({
        "id": id,
        "fields": {
            "Created": "2026-01-01T00:00:00Z",
            "Modified": "2026-01-02T00:00:00Z",
            "Title": title,
            "Count": count,
            "Active": active,
            "Score": score
        },
        "@odata.etag": "fixture-etag"
    })
}

async fn start_mock_graph(pages: Vec<Vec<Value>>) -> SyncFixture {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock graph");
    let addr = listener.local_addr().expect("mock graph addr");
    let pages = Arc::new(Mutex::new(pages));
    let graph_base = format!("http://{addr}/v1.0");
    let columns = vec![
        column("Title", "text"),
        column("Count", "number"),
        column("Active", "boolean"),
        column("Score", "number"),
    ];

    let token_route = || async {
        Json(json!({
            "access_token": "fixture-token",
            "token_type": "Bearer",
            "expires_in": 3600
        }))
    };

    let site_route = |headers: axum::http::HeaderMap| async move {
        assert_eq!(
            headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()),
            Some("Bearer fixture-token")
        );
        Json(json!({
            "id": "site1",
            "name": "Ops",
            "webUrl": SITE_URL
        }))
    };

    let list_route = || async {
        Json(json!({
            "id": "list1",
            "name": "Items",
            "displayName": "Items",
            "webUrl": "https://contoso.sharepoint.com/sites/Ops/Lists/Items"
        }))
    };

    let columns_route = || async move { Json(json!({"value": columns})) };

    let items_handler = Arc::clone(&pages);
    let items_route = move |Query(query): Query<HashMap<String, String>>| {
        let pages = Arc::clone(&items_handler);
        let graph_base = graph_base.clone();
        async move {
            let page: usize = query.get("page").and_then(|v| v.parse().ok()).unwrap_or(0);
            let pages = pages.lock().expect("lock pages");
            let value = pages.get(page).cloned().unwrap_or_default();
            let next_link = if page + 1 < pages.len() {
                Some(format!(
                    "{graph_base}/sites/site1/lists/list1/items?page={}",
                    page + 1
                ))
            } else {
                None
            };
            Json(json!({
                "value": value,
                "@odata.nextLink": next_link
            }))
        }
    };

    let app = Router::new()
        .route("/{tenant}/oauth2/v2.0/token", post(token_route))
        .route(
            "/v1.0/sites/contoso.sharepoint.com:/sites/Ops",
            get(site_route),
        )
        .route("/v1.0/sites/site1/lists/{list}", get(list_route))
        .route("/v1.0/sites/site1/lists/list1/columns", get(columns_route))
        .route("/v1.0/sites/site1/lists/list1/items", get(items_route));
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve mock graph");
    });

    SyncFixture { addr, pages }
}

fn set_pages(fixture: &SyncFixture, pages: Vec<Vec<Value>>) {
    *fixture.pages.lock().expect("lock pages") = pages;
}

async fn setup_app(authority: String, graph_base: String) -> (Router, PgPool, String) {
    let database_url =
        SecretString::from(std::env::var("DATABASE_URL").expect("DATABASE_URL is required"));
    let pool = db::connect(&database_url).await.expect("connect database");
    db::migrate(&pool).await.expect("run migrations");
    let suffix = Uuid::new_v4();
    let super_email = format!("phase7-super-{suffix}@example.test");
    let password = SecretString::from(PASSWORD.to_string());
    let mut transaction = pool.begin().await.expect("begin transaction");
    bootstrap::superadmin(&mut transaction, &super_email, &password)
        .await
        .expect("bootstrap superadmin");
    transaction.commit().await.expect("commit bootstrap");
    let key = Arc::new(
        EncryptionKey::from_secret(&SecretString::from(KEY_HEX.to_string()), "v1")
            .expect("test encryption key"),
    );
    let app = health::routes_with_graph_base(
        pool.clone(),
        PathBuf::from("frontend/dist"),
        12,
        false,
        vec!["http://localhost:8080".to_string()],
        key,
        Some("fixture-tenant".to_string()),
        Some("fixture-client".to_string()),
        authority,
        graph_base,
    );
    (app, pool, super_email)
}

async fn body_bytes(response: Response) -> Bytes {
    to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read body")
}

async fn body_json(response: Response) -> Value {
    serde_json::from_slice(&body_bytes(response).await).expect("parse json body")
}

async fn body_json_status(response: Response, expected: StatusCode) -> Value {
    let status = response.status();
    let bytes = body_bytes(response).await;
    assert_eq!(
        status,
        expected,
        "unexpected response body: {}",
        String::from_utf8_lossy(&bytes)
    );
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

async fn prepare_connection(app: &Router, cookie: &str, csrf: &str, table: &str) -> Uuid {
    let response = request(
        app,
        "POST",
        "/api/connections",
        Some(cookie),
        Some(csrf),
        Some(json!({
            "name": format!("phase7-{}", Uuid::new_v4()),
            "site_url": SITE_URL,
            "list_id": "Items",
            "username": "fixture@example.test",
            "password": FIXTURE_PASSWORD
        })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let id = body_json(response).await["id"]
        .as_str()
        .expect("connection id")
        .to_string();
    let id = Uuid::parse_str(&id).expect("uuid");
    let applied = request(
        app,
        "POST",
        &format!("/api/connections/{id}/schema/apply"),
        Some(cookie),
        Some(csrf),
        Some(json!({"target_table": table, "overrides": []})),
    )
    .await;
    let _ = body_json_status(applied, StatusCode::OK).await;
    id
}

fn unique_table() -> String {
    format!("sp_phase7_{}", Uuid::new_v4().simple())
}

async fn row_count(pool: &PgPool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM \"public\".\"{table}\""
    )))
    .fetch_one(pool)
    .await
    .expect("count rows")
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_full_sync_paginates_upserts_idempotently_and_logs_progress() {
    let fixture = start_mock_graph(vec![
        vec![
            item("item-1", "First", json!(42), true, json!(1.25)),
            item("item-2", "Second", json!(7), false, json!(2.5)),
        ],
        vec![
            item("item-2", "Second Updated", json!(8), true, json!(3.5)),
            item("item-3", "Third", json!(9), true, json!(7.5)),
            json!({"id": "item-4", "fields": {}, "@odata.etag": "gone", "@removed": {}}),
        ],
    ])
    .await;
    let authority = format!("http://{}", fixture.addr);
    let graph_base = format!("http://{}/v1.0", fixture.addr);
    let (app, pool, email) = setup_app(authority, graph_base).await;
    let (cookie, csrf) = login(&app, &email).await;
    let table = unique_table();
    let id = prepare_connection(&app, &cookie, &csrf, &table).await;

    let first = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/full"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({"page_size": 2, "batch_size": 3})),
    )
    .await;
    let first = body_json_status(first, StatusCode::OK).await;
    assert_eq!(first["status"], "success");
    assert_eq!(first["pages_read"], 2);
    assert_eq!(first["items_read"], 5);
    assert_eq!(first["items_inserted"], 3);
    assert_eq!(first["items_updated"], 1);
    assert_eq!(first["items_skipped"], 1);
    assert_eq!(first["batches_applied"], 2);
    let run_id = first["run_id"].as_str().expect("run id");

    let run = body_json(
        request(
            &app,
            "GET",
            &format!("/api/connections/{id}/sync/runs/{run_id}"),
            Some(&cookie),
            None,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(run["status"], "success");
    assert_eq!(run["items_written"], 4);
    assert_eq!(run["errors"].as_array().expect("errors").len(), 0);

    let state_status: String =
        sqlx::query_scalar("SELECT status FROM sync_states WHERE connection_id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .expect("sync state");
    assert_eq!(state_status, "success");
    assert_eq!(row_count(&pool, &table).await, 3);

    let title: String = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT title FROM \"public\".\"{table}\" WHERE sharepoint_item_id = 'item-2'"
    )))
    .fetch_one(&pool)
    .await
    .expect("item-2 title");
    assert_eq!(title, "Second Updated");

    let second = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/full"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({"page_size": 2, "batch_size": 3})),
    )
    .await;
    let second = body_json_status(second, StatusCode::OK).await;
    assert_eq!(second["status"], "success");
    assert_eq!(second["items_inserted"], 0);
    assert_eq!(second["items_updated"], 4);
    assert_eq!(second["items_skipped"], 1);
    assert_eq!(row_count(&pool, &table).await, 3);

    set_pages(
        &fixture,
        vec![vec![
            item("item-1", "First", json!(42), true, json!(1.25)),
            item("item-2", "Second Updated", json!(8), true, json!(3.5)),
        ]],
    );
    let third = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/full"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({"page_size": 2, "batch_size": 3})),
    )
    .await;
    let third = body_json_status(third, StatusCode::OK).await;
    assert_eq!(third["status"], "success");
    assert_eq!(third["items_deleted"], 1);
    assert_eq!(row_count(&pool, &table).await, 3);
    let missing_deleted: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT is_deleted FROM \"public\".\"{table}\" WHERE sharepoint_item_id = 'item-3'"
    )))
    .fetch_one(&pool)
    .await
    .expect("missing item tombstone");
    assert!(missing_deleted);

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action IN ('sync.run_started', 'sync.run_succeeded') AND target_id = $1",
    )
    .bind(id.to_string())
    .fetch_one(&pool)
    .await
    .expect("audit count");
    assert_eq!(audit_count, 6);
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_full_sync_batch_failure_marks_run_failed_without_false_success() {
    let fixture = start_mock_graph(vec![vec![
        item("item-1", "Valid", json!(1), true, json!(1.0)),
        item("item-2", "Broken", json!("not-a-number"), true, json!(2.0)),
        item("item-3", "Never Reached", json!(3), true, json!(3.0)),
    ]])
    .await;
    let authority = format!("http://{}", fixture.addr);
    let graph_base = format!("http://{}/v1.0", fixture.addr);
    let (app, pool, email) = setup_app(authority, graph_base).await;
    let (cookie, csrf) = login(&app, &email).await;
    let table = unique_table();
    let id = prepare_connection(&app, &cookie, &csrf, &table).await;

    let failed = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/full"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({"batch_size": 1})),
    )
    .await;
    let failed = body_json_status(failed, StatusCode::BAD_REQUEST).await;
    assert_eq!(failed["error"], "invalid_field_value");
    let run_id = body_json(
        request(
            &app,
            "GET",
            &format!("/api/connections/{id}/sync/runs"),
            Some(&cookie),
            None,
            None,
        )
        .await,
    )
    .await[0]["id"]
        .as_str()
        .expect("run id")
        .to_string();

    let run = body_json(
        request(
            &app,
            "GET",
            &format!("/api/connections/{id}/sync/runs/{run_id}"),
            Some(&cookie),
            None,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(run["status"], "failed");
    assert_eq!(run["error_code"], "invalid_field_value");
    assert_eq!(run["items_inserted"], 1);
    assert_eq!(run["items_written"], 1);
    assert_eq!(run["errors"].as_array().expect("errors").len(), 1);
    assert_eq!(row_count(&pool, &table).await, 1);

    let state_status: String =
        sqlx::query_scalar("SELECT status FROM sync_states WHERE connection_id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .expect("sync state");
    assert_eq!(state_status, "failed");
    let failure_audit: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'sync.run_failed' AND target_id = $1",
    )
    .bind(id.to_string())
    .fetch_one(&pool)
    .await
    .expect("failure audit");
    assert_eq!(failure_audit, 1);

    set_pages(
        &fixture,
        vec![vec![
            item("item-1", "Valid", json!(1), true, json!(1.0)),
            item("item-2", "Fixed", json!(2), true, json!(2.0)),
            item("item-3", "Recovered", json!(3), true, json!(3.0)),
        ]],
    );
    let recovered = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/full"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({"batch_size": 1})),
    )
    .await;
    let recovered = body_json_status(recovered, StatusCode::OK).await;
    assert_eq!(recovered["status"], "success");
    assert_eq!(recovered["items_inserted"], 2);
    assert_eq!(recovered["items_updated"], 1);
    assert_eq!(row_count(&pool, &table).await, 3);
}
