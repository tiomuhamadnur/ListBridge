use axum::Json;
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::Query;
use axum::http::Request;
use axum::http::StatusCode;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, RETRY_AFTER, SET_COOKIE};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use listbridge::bootstrap;
use listbridge::db;
use listbridge::health;
use listbridge::security::EncryptionKey;
use secrecy::SecretString;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::{BTreeSet, HashMap};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "Integration-Pass-9xY2";
const FIXTURE_PASSWORD: &str = "Fixture-Graph-Pass!9x";
const KEY_HEX: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const SITE_URL: &str = "https://contoso.sharepoint.com/sites/Ops";

#[derive(Default)]
struct MockState {
    full_pages: Vec<Vec<Value>>,
    fail_full_page: Option<usize>,
    delta_supported: bool,
    delta_pages: HashMap<String, Vec<Vec<Value>>>,
    delta_next_token: HashMap<String, String>,
    invalid_cursors: BTreeSet<String>,
    fail_delta_token: Option<String>,
}

struct SyncFixture {
    addr: SocketAddr,
    graph_base: String,
    state: Arc<Mutex<MockState>>,
}

impl SyncFixture {
    fn delta_url(&self, token: &str) -> String {
        format!(
            "{}/sites/site1/lists/list1/items/delta?$deltaToken={}",
            self.graph_base, token
        )
    }

    fn set_state(&self, update: impl FnOnce(&mut MockState)) {
        let mut state = self.state.lock().expect("lock mock state");
        update(&mut state);
    }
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

fn item(id: &str, title: &str) -> Value {
    json!({
        "id": id,
        "fields": {
            "Created": "2026-01-01T00:00:00Z",
            "Modified": "2026-01-02T00:00:00Z",
            "Title": title
        },
        "@odata.etag": "fixture-etag"
    })
}

fn removed(id: &str) -> Value {
    json!({"id": id, "@odata.etag": "gone", "@removed": {}})
}

fn graph_error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error": {"code": code, "message": message}})),
    )
        .into_response()
}

async fn start_mock_graph(initial: MockState) -> SyncFixture {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock graph");
    let addr = listener.local_addr().expect("mock graph addr");
    let graph_base = format!("http://{addr}/v1.0");
    let state = Arc::new(Mutex::new(initial));
    let columns = vec![column("Title", "text")];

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
        Json(json!({"id": "site1", "name": "Ops", "webUrl": SITE_URL}))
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

    let full_state = Arc::clone(&state);
    let full_base = graph_base.clone();
    let full_route = move |Query(query): Query<HashMap<String, String>>| {
        let state = Arc::clone(&full_state);
        let base = full_base.clone();
        async move {
            let page: usize = query.get("page").and_then(|v| v.parse().ok()).unwrap_or(0);
            let state = state.lock().expect("lock mock state");
            if state.fail_full_page == Some(page) {
                return graph_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "serviceUnavailable",
                    "page failed",
                );
            }
            let value = state.full_pages.get(page).cloned().unwrap_or_default();
            let next_link = if page + 1 < state.full_pages.len() {
                Some(format!(
                    "{base}/sites/site1/lists/list1/items?page={}",
                    page + 1
                ))
            } else {
                None
            };
            Json(json!({"value": value, "@odata.nextLink": next_link})).into_response()
        }
    };

    let delta_state = Arc::clone(&state);
    let delta_base = graph_base.clone();
    let delta_route = move |Query(query): Query<HashMap<String, String>>| {
        let state = Arc::clone(&delta_state);
        let base = delta_base.clone();
        async move {
            let token = query
                .get("$deltaToken")
                .or_else(|| query.get("delta"))
                .cloned()
                .unwrap_or_else(|| "baseline".to_string());
            let page: usize = query.get("page").and_then(|v| v.parse().ok()).unwrap_or(0);
            let state = state.lock().expect("lock mock state");
            if !state.delta_supported {
                return graph_error(
                    StatusCode::NOT_FOUND,
                    "notSupported",
                    "delta query is not supported",
                );
            }
            let delta_link =
                format!("{base}/sites/site1/lists/list1/items/delta?$deltaToken={token}");
            if state.invalid_cursors.contains(&delta_link) {
                return graph_error(
                    StatusCode::GONE,
                    "syncStateNotFound",
                    "delta cursor expired",
                );
            }
            if state.fail_delta_token.as_deref() == Some(delta_link.as_str()) {
                return (
                    StatusCode::TOO_MANY_REQUESTS,
                    [(RETRY_AFTER, "0")],
                    Json(json!({"error": {"code": "tooManyRequests", "message": "slow down"}})),
                )
                    .into_response();
            }
            let pages = state.delta_pages.get(&token).cloned().unwrap_or_default();
            let value = pages.get(page).cloned().unwrap_or_default();
            let next_link = if page + 1 < pages.len() {
                Some(format!(
                    "{base}/sites/site1/lists/list1/items/delta?$deltaToken={token}&page={}",
                    page + 1
                ))
            } else {
                None
            };
            let response_delta_link = state.delta_next_token.get(&token).map(|next| {
                format!("{base}/sites/site1/lists/list1/items/delta?$deltaToken={next}")
            });
            Json(json!({
                "value": value,
                "@odata.nextLink": next_link,
                "@odata.deltaLink": if next_link.is_none() { response_delta_link } else { None }
            }))
            .into_response()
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
        .route("/v1.0/sites/site1/lists/list1/items", get(full_route))
        .route(
            "/v1.0/sites/site1/lists/list1/items/delta",
            get(delta_route),
        );
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve mock graph");
    });

    SyncFixture {
        addr,
        graph_base,
        state,
    }
}

async fn setup_app(authority: String, graph_base: String) -> (Router, PgPool, String) {
    let database_url =
        SecretString::from(std::env::var("DATABASE_URL").expect("DATABASE_URL is required"));
    let pool = db::connect(&database_url).await.expect("connect database");
    db::migrate(&pool).await.expect("run migrations");
    let suffix = Uuid::new_v4();
    let super_email = format!("phase8-super-{suffix}@example.test");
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
            "name": format!("phase8-{}", Uuid::new_v4()),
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
    format!("sp_phase8_{}", Uuid::new_v4().simple())
}

async fn row_info(pool: &PgPool, table: &str, item_id: &str) -> Option<(String, bool)> {
    sqlx::query_as::<_, (String, bool)>(sqlx::AssertSqlSafe(format!(
        "SELECT title, is_deleted FROM \"public\".\"{table}\" WHERE sharepoint_item_id = $1"
    )))
    .bind(item_id)
    .fetch_optional(pool)
    .await
    .expect("read target row")
}

async fn cursor(pool: &PgPool, connection_id: Uuid) -> Option<String> {
    sqlx::query_scalar::<_, Option<String>>(
        "SELECT COALESCE(delta_link, last_cursor) FROM sync_states WHERE connection_id = $1",
    )
    .bind(connection_id)
    .fetch_one(pool)
    .await
    .expect("read cursor")
}

async fn delta_supported(pool: &PgPool, connection_id: Uuid) -> Option<bool> {
    sqlx::query_scalar::<_, Option<bool>>(
        "SELECT delta_supported FROM sync_states WHERE connection_id = $1",
    )
    .bind(connection_id)
    .fetch_one(pool)
    .await
    .expect("read delta_supported")
}

async fn last_run_field(pool: &PgPool, connection_id: Uuid, column: &str) -> i32 {
    let sql = format!(
        "SELECT {column} FROM sync_runs WHERE connection_id = $1 ORDER BY started_at DESC, id DESC LIMIT 1"
    );
    sqlx::query_scalar::<_, i32>(sqlx::AssertSqlSafe(sql))
        .bind(connection_id)
        .fetch_one(pool)
        .await
        .expect("read run counter")
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_delta_commits_tombstones_and_recovers_invalid_cursor() {
    let fixture = start_mock_graph(MockState {
        full_pages: vec![vec![item("i1", "One"), item("i2", "Two")]],
        delta_supported: true,
        delta_pages: HashMap::from([(
            "baseline".to_string(),
            vec![vec![item("i1", "One"), item("i2", "Two")]],
        )]),
        delta_next_token: HashMap::from([("baseline".to_string(), "t1".to_string())]),
        ..Default::default()
    })
    .await;
    let authority = format!("http://{}", fixture.addr);
    let (app, pool, email) = setup_app(authority, fixture.graph_base.clone()).await;
    let (cookie, csrf) = login(&app, &email).await;
    let table = unique_table();
    let id = prepare_connection(&app, &cookie, &csrf, &table).await;

    let full = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/full"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    let full = body_json_status(full, StatusCode::OK).await;
    assert_eq!(full["status"], "success");
    assert_eq!(cursor(&pool, id).await, None);

    let baseline = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/incremental"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    let baseline = body_json_status(baseline, StatusCode::OK).await;
    assert_eq!(baseline["run_type"], "delta");
    assert_eq!(baseline["items_inserted"], 0);
    assert_eq!(baseline["items_updated"], 2);
    let cursor_t1 = fixture.delta_url("t1");
    assert_eq!(cursor(&pool, id).await.as_deref(), Some(cursor_t1.as_str()));
    assert_eq!(delta_supported(&pool, id).await, Some(true));

    let state = request(
        &app,
        "GET",
        &format!("/api/connections/{id}/sync/state"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    let state = body_json_status(state, StatusCode::OK).await;
    assert_eq!(state["has_cursor"], true);
    assert_eq!(state["delta_supported"], true);
    assert!(state.get("delta_link").is_none());

    fixture.set_state(|mock| {
        mock.delta_pages.insert(
            "t1".to_string(),
            vec![vec![
                item("i2", "Two Updated"),
                item("i3", "Three"),
                removed("i1"),
            ]],
        );
        mock.delta_next_token
            .insert("t1".to_string(), "t2".to_string());
    });

    let delta = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/incremental"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    let delta = body_json_status(delta, StatusCode::OK).await;
    assert_eq!(delta["run_type"], "delta");
    assert_eq!(delta["items_inserted"], 1);
    assert_eq!(delta["items_updated"], 1);
    assert_eq!(delta["items_deleted"], 1);
    assert_eq!(
        row_info(&pool, &table, "i1").await,
        Some(("One".to_string(), true))
    );
    assert_eq!(
        row_info(&pool, &table, "i2").await,
        Some(("Two Updated".to_string(), false))
    );
    assert_eq!(
        row_info(&pool, &table, "i3").await,
        Some(("Three".to_string(), false))
    );
    let cursor_t2 = fixture.delta_url("t2");
    assert_eq!(cursor(&pool, id).await.as_deref(), Some(cursor_t2.as_str()));

    fixture.set_state(|mock| {
        mock.invalid_cursors.insert(cursor_t2.clone());
        mock.full_pages = vec![vec![item("i2", "Two Updated"), item("i4", "Four")]];
        mock.delta_pages
            .insert("baseline".to_string(), vec![vec![]]);
        mock.delta_next_token
            .insert("baseline".to_string(), "t3".to_string());
    });

    let recovered = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/incremental"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    let recovered = body_json_status(recovered, StatusCode::OK).await;
    assert_eq!(recovered["run_type"], "reconciliation");
    assert_eq!(recovered["fallback_reason"], "invalid_delta_cursor");
    assert_eq!(recovered["items_inserted"], 1);
    assert_eq!(recovered["items_deleted"], 1);
    assert_eq!(
        row_info(&pool, &table, "i3").await,
        Some(("Three".to_string(), true))
    );
    assert_eq!(
        row_info(&pool, &table, "i4").await,
        Some(("Four".to_string(), false))
    );
    let cursor_t3 = fixture.delta_url("t3");
    assert_eq!(cursor(&pool, id).await.as_deref(), Some(cursor_t3.as_str()));
    assert_eq!(delta_supported(&pool, id).await, Some(true));
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_failed_delta_does_not_advance_cursor() {
    let fixture = start_mock_graph(MockState {
        delta_supported: true,
        delta_pages: HashMap::from([("baseline".to_string(), vec![vec![item("i1", "One")]])]),
        delta_next_token: HashMap::from([("baseline".to_string(), "t1".to_string())]),
        ..Default::default()
    })
    .await;
    let authority = format!("http://{}", fixture.addr);
    let (app, pool, email) = setup_app(authority, fixture.graph_base.clone()).await;
    let (cookie, csrf) = login(&app, &email).await;
    let id = prepare_connection(&app, &cookie, &csrf, &unique_table()).await;

    let baseline = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/incremental"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    let _ = body_json_status(baseline, StatusCode::OK).await;
    let cursor_t1 = fixture.delta_url("t1");
    assert_eq!(cursor(&pool, id).await.as_deref(), Some(cursor_t1.as_str()));

    fixture.set_state(|mock| {
        mock.fail_delta_token = Some(cursor_t1.clone());
    });
    let failed = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/incremental"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    let failed = body_json_status(failed, StatusCode::TOO_MANY_REQUESTS).await;
    assert_eq!(failed["error"], "graph_throttling");
    assert_eq!(cursor(&pool, id).await.as_deref(), Some(cursor_t1.as_str()));
    assert_eq!(last_run_field(&pool, id, "retry_count").await, 2);
    assert_eq!(last_run_field(&pool, id, "throttling_count").await, 2);

    let runs = request(
        &app,
        "GET",
        &format!("/api/connections/{id}/sync/runs?limit=1"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    let runs = body_json_status(runs, StatusCode::OK).await;
    assert_eq!(runs[0]["status"], "failed");
    assert_eq!(runs[0]["run_type"], "delta");
    assert_eq!(runs[0]["errors"][0]["error_code"], "graph_throttling");
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_reconciliation_failure_never_deletes_items() {
    let fixture = start_mock_graph(MockState {
        full_pages: vec![vec![item("i1", "One"), item("i2", "Two")]],
        delta_supported: true,
        delta_pages: HashMap::from([("baseline".to_string(), vec![vec![]])]),
        delta_next_token: HashMap::from([("baseline".to_string(), "t_ok".to_string())]),
        ..Default::default()
    })
    .await;
    let authority = format!("http://{}", fixture.addr);
    let (app, pool, email) = setup_app(authority, fixture.graph_base.clone()).await;
    let (cookie, csrf) = login(&app, &email).await;
    let table = unique_table();
    let id = prepare_connection(&app, &cookie, &csrf, &table).await;

    let full = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/full"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    let _ = body_json_status(full, StatusCode::OK).await;

    fixture.set_state(|mock| {
        mock.full_pages = vec![vec![item("i1", "One")], vec![item("i3", "Three")]];
        mock.fail_full_page = Some(1);
    });
    let failed = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/reconcile"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    let _ = body_json_status(failed, StatusCode::BAD_GATEWAY).await;
    assert_eq!(
        row_info(&pool, &table, "i2").await,
        Some(("Two".to_string(), false))
    );
    assert_eq!(last_run_field(&pool, id, "items_deleted").await, 0);
    assert_eq!(cursor(&pool, id).await, None);

    fixture.set_state(|mock| {
        mock.fail_full_page = None;
        mock.full_pages = vec![vec![item("i1", "One"), item("i3", "Three")]];
    });
    let success = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/reconcile"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    let success = body_json_status(success, StatusCode::OK).await;
    assert_eq!(success["run_type"], "reconciliation");
    assert_eq!(success["items_deleted"], 1);
    assert_eq!(
        row_info(&pool, &table, "i2").await,
        Some(("Two".to_string(), true))
    );
    assert_eq!(
        row_info(&pool, &table, "i3").await,
        Some(("Three".to_string(), false))
    );
    assert_eq!(
        cursor(&pool, id).await.as_deref(),
        Some(fixture.delta_url("t_ok").as_str())
    );
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_delta_unsupported_falls_back_to_reconciliation() {
    let fixture = start_mock_graph(MockState {
        full_pages: vec![vec![item("i1", "One"), item("i2", "Two")]],
        delta_supported: false,
        ..Default::default()
    })
    .await;
    let authority = format!("http://{}", fixture.addr);
    let (app, pool, email) = setup_app(authority, fixture.graph_base.clone()).await;
    let (cookie, csrf) = login(&app, &email).await;
    let table = unique_table();
    let id = prepare_connection(&app, &cookie, &csrf, &table).await;

    let first = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/incremental"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    let first = body_json_status(first, StatusCode::OK).await;
    assert_eq!(first["run_type"], "reconciliation");
    assert_eq!(first["fallback_reason"], "delta_unsupported");
    assert_eq!(first["items_inserted"], 2);
    assert_eq!(delta_supported(&pool, id).await, Some(false));
    assert_eq!(cursor(&pool, id).await, None);

    fixture.set_state(|mock| {
        mock.full_pages = vec![vec![item("i1", "One")]];
    });
    let second = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/sync/incremental"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    let second = body_json_status(second, StatusCode::OK).await;
    assert_eq!(second["run_type"], "reconciliation");
    assert_eq!(second["fallback_reason"], "delta_unsupported");
    assert_eq!(second["items_deleted"], 1);
    assert_eq!(
        row_info(&pool, &table, "i2").await,
        Some(("Two".to_string(), true))
    );
}
