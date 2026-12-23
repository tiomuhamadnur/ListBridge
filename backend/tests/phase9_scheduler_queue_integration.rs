use axum::Json;
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::Query;
use axum::http::Request;
use axum::http::StatusCode;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use chrono::{DateTime, Duration, Utc};
use listbridge::auth::AppState;
use listbridge::bootstrap;
use listbridge::db;
use listbridge::health;
use listbridge::security::EncryptionKey;
use listbridge::sync::queue;
use listbridge::sync::scheduler;
use secrecy::SecretString;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "Integration-Pass-9xY2";
const FIXTURE_PASSWORD: &str = "Fixture-Graph-Pass!9x";
const KEY_HEX: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const SITE_URL: &str = "https://contoso.sharepoint.com/sites/Ops";

static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct SyncFixture {
    addr: SocketAddr,
    graph_base: String,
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

async fn start_mock_graph() -> SyncFixture {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock graph");
    let addr = listener.local_addr().expect("mock graph addr");
    let graph_base = format!("http://{addr}/v1.0");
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

    let full_route = move |Query(query): Query<HashMap<String, String>>| async move {
        let page: usize = query.get("page").and_then(|v| v.parse().ok()).unwrap_or(0);
        let value = if page == 0 {
            vec![item("i1", "One")]
        } else {
            vec![]
        };
        Json(json!({"value": value, "@odata.nextLink": Value::Null})).into_response()
    };

    let delta_base = graph_base.clone();
    let delta_route = move |Query(query): Query<HashMap<String, String>>| {
        let base = delta_base.clone();
        async move {
            let token = query
                .get("$deltaToken")
                .or_else(|| query.get("delta"))
                .cloned()
                .unwrap_or_else(|| "baseline".to_string());
            let value = if token == "baseline" {
                vec![item("i1", "One")]
            } else {
                vec![]
            };
            let delta_link = format!("{base}/sites/site1/lists/list1/items/delta?$deltaToken=t1");
            Json(json!({
                "value": value,
                "@odata.nextLink": Value::Null,
                "@odata.deltaLink": delta_link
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

    SyncFixture { addr, graph_base }
}

async fn setup_app(authority: String, graph_base: String) -> (Router, PgPool, String) {
    let database_url =
        SecretString::from(std::env::var("DATABASE_URL").expect("DATABASE_URL is required"));
    let pool = db::connect(&database_url).await.expect("connect database");
    db::migrate(&pool).await.expect("run migrations");
    let suffix = Uuid::new_v4();
    let super_email = format!("phase9-super-{suffix}@example.test");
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

fn worker_state(pool: &PgPool, fixture: &SyncFixture) -> AppState {
    AppState {
        pool: pool.clone(),
        session_ttl_hours: 12,
        cookie_secure: false,
        encryption_key: Arc::new(
            EncryptionKey::from_secret(&SecretString::from(KEY_HEX.to_string()), "v1")
                .expect("test encryption key"),
        ),
        graph_tenant_id: Some("fixture-tenant".to_string()),
        graph_client_id: Some("fixture-client".to_string()),
        graph_authority: format!("http://{}", fixture.addr),
        graph_base_url: fixture.graph_base.clone(),
    }
}

async fn reset_scheduler_state(pool: &PgPool) {
    sqlx::query("DELETE FROM sync_jobs")
        .execute(pool)
        .await
        .expect("clear sync jobs");
    sqlx::query("DELETE FROM sync_schedules")
        .execute(pool)
        .await
        .expect("clear sync schedules");
    sqlx::query(
        "UPDATE app_settings SET value = '{\"enabled\": false}'::jsonb WHERE key = 'maintenance_mode'",
    )
    .execute(pool)
    .await
    .expect("reset maintenance mode");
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
            "name": format!("phase9-{}", Uuid::new_v4()),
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
    format!("sp_phase9_{}", Uuid::new_v4().simple())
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

async fn connection_job_ids(pool: &PgPool, connection_id: Uuid) -> Vec<Uuid> {
    sqlx::query_scalar("SELECT id FROM sync_jobs WHERE connection_id = $1 ORDER BY created_at")
        .bind(connection_id)
        .fetch_all(pool)
        .await
        .expect("read jobs")
}

async fn make_due(pool: &PgPool, connection_id: Uuid) {
    sqlx::query(
        "UPDATE sync_schedules SET next_run_at = now() - interval '1 second' WHERE connection_id = $1",
    )
    .bind(connection_id)
    .execute(pool)
    .await
    .expect("make schedule due");
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_dynamic_interval_and_overlap_scheduling() {
    let _guard = TEST_LOCK.lock().await;
    let fixture = start_mock_graph().await;
    let (app, pool, email) = setup_app(
        format!("http://{}", fixture.addr),
        fixture.graph_base.clone(),
    )
    .await;
    reset_scheduler_state(&pool).await;
    let (cookie, csrf) = login(&app, &email).await;
    let table = unique_table();
    let connection_id = prepare_connection(&app, &cookie, &csrf, &table).await;

    let first = request(
        &app,
        "PUT",
        &format!("/api/connections/{connection_id}/sync/schedule"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({"interval_seconds": 3600, "job_type": "full"})),
    )
    .await;
    let first = body_json_status(first, StatusCode::OK).await;
    assert_eq!(first["interval_seconds"], 3600);
    assert_eq!(first["job_type"], "full");
    let first_next: DateTime<Utc> = first["next_run_at"].as_str().unwrap().parse().unwrap();
    assert!(first_next > Utc::now() + Duration::seconds(3595));

    let changed = request(
        &app,
        "PUT",
        &format!("/api/connections/{connection_id}/sync/schedule"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({"interval_seconds": 1})),
    )
    .await;
    let changed = body_json_status(changed, StatusCode::OK).await;
    assert_eq!(changed["interval_seconds"], 1);
    let next: DateTime<Utc> = changed["next_run_at"].as_str().unwrap().parse().unwrap();
    assert!(next <= Utc::now() + Duration::seconds(2));

    make_due(&pool, connection_id).await;
    let outcome = scheduler::dispatch_due_schedules(&pool, Utc::now())
        .await
        .expect("dispatch due schedules");
    assert_eq!(outcome.due, 1);
    assert_eq!(outcome.dispatched.len(), 1);
    assert_eq!(connection_job_ids(&pool, connection_id).await.len(), 1);
    let initial = queue::claim_next_job(&pool, "worker-0", 60, Utc::now())
        .await
        .expect("claim initial job")
        .expect("initial job");
    assert!(
        queue::complete_job(&pool, initial.id, "worker-0")
            .await
            .expect("complete initial job")
    );

    sqlx::query(
        "INSERT INTO sync_runs (connection_id, status, run_type) VALUES ($1, 'running', 'full')",
    )
    .bind(connection_id)
    .execute(&pool)
    .await
    .expect("insert active run");

    make_due(&pool, connection_id).await;
    let skipped = scheduler::dispatch_due_schedules(&pool, Utc::now())
        .await
        .expect("dispatch overlap");
    assert_eq!(skipped.skipped_overlap, vec![connection_id]);
    assert!(skipped.dispatched.is_empty());
    assert!(
        queue::claim_next_job(&pool, "worker-1", 60, Utc::now())
            .await
            .expect("claim blocked by active run")
            .is_none()
    );
    let overlap_at: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_skipped_overlap_at FROM sync_schedules WHERE connection_id = $1",
    )
    .bind(connection_id)
    .fetch_one(&pool)
    .await
    .expect("read overlap timestamp");
    assert!(overlap_at.is_some());

    sqlx::query(
        "UPDATE sync_runs SET status = 'success', finished_at = now() WHERE connection_id = $1",
    )
    .bind(connection_id)
    .execute(&pool)
    .await
    .expect("finish active run");

    make_due(&pool, connection_id).await;
    let resumed = scheduler::dispatch_due_schedules(&pool, Utc::now())
        .await
        .expect("dispatch after active run");
    assert_eq!(resumed.dispatched.len(), 1);
    let claimed = queue::claim_next_job(&pool, "worker-1", 60, Utc::now())
        .await
        .expect("claim after active run")
        .expect("claimed job");
    assert_eq!(claimed.connection_id, connection_id);
    assert!(
        queue::claim_next_job(&pool, "worker-2", 60, Utc::now())
            .await
            .expect("second claim blocked by active lease")
            .is_none()
    );
    assert!(
        queue::complete_job(&pool, claimed.id, "worker-1")
            .await
            .expect("complete job")
    );
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_expired_lease_recovers_and_retry_backoff() {
    let _guard = TEST_LOCK.lock().await;
    let fixture = start_mock_graph().await;
    let (app, pool, email) = setup_app(
        format!("http://{}", fixture.addr),
        fixture.graph_base.clone(),
    )
    .await;
    reset_scheduler_state(&pool).await;
    let (cookie, csrf) = login(&app, &email).await;
    let table = unique_table();
    let connection_id = prepare_connection(&app, &cookie, &csrf, &table).await;

    let job_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO sync_jobs (connection_id, job_type, status, payload, run_after)
        VALUES ($1, 'incremental', 'queued', '{"mode":"incremental"}', now())
        RETURNING id
        "#,
    )
    .bind(connection_id)
    .fetch_one(&pool)
    .await
    .expect("enqueue job");

    let first = queue::claim_next_job(&pool, "worker-A", 60, Utc::now())
        .await
        .expect("first claim")
        .expect("job claimed");
    assert_eq!(first.id, job_id);
    assert_eq!(first.attempts, 1);
    assert_eq!(first.locked_by.as_deref(), Some("worker-A"));

    sqlx::query("UPDATE sync_jobs SET locked_until = now() - interval '1 second' WHERE id = $1")
        .bind(job_id)
        .execute(&pool)
        .await
        .expect("expire lease");

    let recovered = queue::claim_next_job(&pool, "worker-B", 60, Utc::now())
        .await
        .expect("claim expired lease")
        .expect("job recovered");
    assert_eq!(recovered.id, job_id);
    assert_eq!(recovered.attempts, 2);
    assert_eq!(recovered.locked_by.as_deref(), Some("worker-B"));

    let retried = queue::fail_job(
        &pool,
        job_id,
        "worker-B",
        "graph_throttling",
        "slow down",
        Some(30),
    )
    .await
    .expect("fail job");
    assert!(retried.requeued);
    assert_eq!(retried.retry_after_seconds, 30);
    let (status, run_after, error_code): (String, DateTime<Utc>, Option<String>) =
        sqlx::query_as("SELECT status, run_after, last_error_code FROM sync_jobs WHERE id = $1")
            .bind(job_id)
            .fetch_one(&pool)
            .await
            .expect("read retry state");
    assert_eq!(status, "queued");
    assert_eq!(error_code.as_deref(), Some("graph_throttling"));
    assert!(run_after > Utc::now() + Duration::seconds(25));
    assert!(
        queue::claim_next_job(&pool, "worker-C", 60, Utc::now())
            .await
            .expect("immediate claim during backoff")
            .is_none()
    );

    let final_attempt =
        queue::claim_next_job(&pool, "worker-C", 60, Utc::now() + Duration::seconds(31))
            .await
            .expect("claim after backoff")
            .expect("job reclaimed");
    assert_eq!(final_attempt.attempts, 3);
    let exhausted = queue::fail_job(
        &pool,
        job_id,
        "worker-C",
        "graph_throttling",
        "still slow",
        Some(30),
    )
    .await
    .expect("fail final attempt");
    assert!(!exhausted.requeued);
    let status: String = sqlx::query_scalar("SELECT status FROM sync_jobs WHERE id = $1")
        .bind(job_id)
        .fetch_one(&pool)
        .await
        .expect("read final status");
    assert_eq!(status, "failed");
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_expired_worker_run_is_recovered_and_exhausted_job_fails() {
    let _guard = TEST_LOCK.lock().await;
    let fixture = start_mock_graph().await;
    let (app, pool, email) = setup_app(
        format!("http://{}", fixture.addr),
        fixture.graph_base.clone(),
    )
    .await;
    reset_scheduler_state(&pool).await;
    let (cookie, csrf) = login(&app, &email).await;
    let table = unique_table();
    let connection_id = prepare_connection(&app, &cookie, &csrf, &table).await;

    let job_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO sync_jobs (connection_id, job_type, status, payload, run_after)
        VALUES ($1, 'incremental', 'queued', '{"mode":"incremental"}', now())
        RETURNING id
        "#,
    )
    .bind(connection_id)
    .fetch_one(&pool)
    .await
    .expect("enqueue job");
    let first = queue::claim_next_job(&pool, "worker-A", 60, Utc::now())
        .await
        .expect("first claim")
        .expect("job claimed");
    assert_eq!(first.id, job_id);

    let stale_run: Uuid = sqlx::query_scalar(
        "INSERT INTO sync_runs (connection_id, job_id, status, run_type) VALUES ($1, $2, 'running', 'delta') RETURNING id",
    )
    .bind(connection_id)
    .bind(job_id)
    .fetch_one(&pool)
    .await
    .expect("insert stale running run");
    sqlx::query("UPDATE sync_jobs SET locked_until = now() - interval '1 second' WHERE id = $1")
        .bind(job_id)
        .execute(&pool)
        .await
        .expect("expire lease");

    let recovered = queue::claim_next_job(&pool, "worker-B", 60, Utc::now())
        .await
        .expect("claim expired lease")
        .expect("job recovered");
    assert_eq!(recovered.id, job_id);
    assert_eq!(recovered.attempts, 2);
    let (status, error_code): (String, Option<String>) =
        sqlx::query_as("SELECT status, error_code FROM sync_runs WHERE id = $1")
            .bind(stale_run)
            .fetch_one(&pool)
            .await
            .expect("read stale run");
    assert_eq!(status, "failed");
    assert_eq!(error_code.as_deref(), Some("worker_lost"));

    sqlx::query(
        "UPDATE sync_jobs SET attempts = max_attempts, locked_until = now() - interval '1 second' WHERE id = $1",
    )
    .bind(job_id)
    .execute(&pool)
    .await
    .expect("exhaust attempts and expire lease");
    assert!(
        queue::claim_next_job(&pool, "worker-C", 60, Utc::now())
            .await
            .expect("claim exhausted job")
            .is_none()
    );
    let (status, error_code): (String, Option<String>) =
        sqlx::query_as("SELECT status, last_error_code FROM sync_jobs WHERE id = $1")
            .bind(job_id)
            .fetch_one(&pool)
            .await
            .expect("read exhausted job");
    assert_eq!(status, "failed");
    assert_eq!(error_code.as_deref(), Some("lease_expired"));
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_maintenance_stops_dispatch_and_manual_sync() {
    let _guard = TEST_LOCK.lock().await;
    let fixture = start_mock_graph().await;
    let (app, pool, email) = setup_app(
        format!("http://{}", fixture.addr),
        fixture.graph_base.clone(),
    )
    .await;
    reset_scheduler_state(&pool).await;
    let (cookie, csrf) = login(&app, &email).await;
    let table = unique_table();
    let connection_id = prepare_connection(&app, &cookie, &csrf, &table).await;

    let scheduled = request(
        &app,
        "PUT",
        &format!("/api/connections/{connection_id}/sync/schedule"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({"interval_seconds": 1, "job_type": "incremental"})),
    )
    .await;
    let _ = body_json_status(scheduled, StatusCode::OK).await;

    let enabled = request(
        &app,
        "PUT",
        "/api/admin/maintenance",
        Some(&cookie),
        Some(&csrf),
        Some(json!({"enabled": true, "reason": "  planned upgrade  "})),
    )
    .await;
    let enabled = body_json_status(enabled, StatusCode::OK).await;
    assert_eq!(enabled["enabled"], true);
    assert_eq!(enabled["reason"], "planned upgrade");

    make_due(&pool, connection_id).await;
    let blocked_dispatch = scheduler::dispatch_due_schedules(&pool, Utc::now())
        .await
        .expect("dispatch during maintenance");
    assert_eq!(blocked_dispatch.skipped_maintenance, 1);
    assert!(blocked_dispatch.dispatched.is_empty());
    assert!(connection_job_ids(&pool, connection_id).await.is_empty());

    let blocked_manual = request(
        &app,
        "POST",
        &format!("/api/connections/{connection_id}/sync/incremental"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    let blocked_manual = body_json_status(blocked_manual, StatusCode::SERVICE_UNAVAILABLE).await;
    assert_eq!(blocked_manual["error"], "maintenance_mode");
    assert_eq!(blocked_manual["message"], "planned upgrade");

    let job_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO sync_jobs (connection_id, job_type, status, payload, run_after)
        VALUES ($1, 'incremental', 'queued', '{"mode":"incremental"}', now())
        RETURNING id
        "#,
    )
    .bind(connection_id)
    .fetch_one(&pool)
    .await
    .expect("insert direct job");
    assert!(
        queue::claim_next_job(&pool, "worker-M", 60, Utc::now())
            .await
            .expect("claim during maintenance")
            .is_none()
    );

    let disabled = request(
        &app,
        "PUT",
        "/api/admin/maintenance",
        Some(&cookie),
        Some(&csrf),
        Some(json!({"enabled": false})),
    )
    .await;
    let disabled = body_json_status(disabled, StatusCode::OK).await;
    assert_eq!(disabled["enabled"], false);
    assert!(disabled.get("reason").is_none());

    let claimed = queue::claim_next_job(&pool, "worker-M", 60, Utc::now())
        .await
        .expect("claim after maintenance")
        .expect("direct job claimed");
    assert_eq!(claimed.id, job_id);
    assert!(
        queue::complete_job(&pool, job_id, "worker-M")
            .await
            .expect("complete direct job")
    );

    let manual = request(
        &app,
        "POST",
        &format!("/api/connections/{connection_id}/sync/incremental"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    let _ = body_json_status(manual, StatusCode::OK).await;

    make_due(&pool, connection_id).await;
    let resumed = scheduler::dispatch_due_schedules(&pool, Utc::now())
        .await
        .expect("dispatch after maintenance");
    assert!(!resumed.dispatched.is_empty());
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_scheduled_job_executes_end_to_end() {
    let _guard = TEST_LOCK.lock().await;
    let fixture = start_mock_graph().await;
    let (app, pool, email) = setup_app(
        format!("http://{}", fixture.addr),
        fixture.graph_base.clone(),
    )
    .await;
    reset_scheduler_state(&pool).await;
    let (cookie, csrf) = login(&app, &email).await;
    let table = unique_table();
    let connection_id = prepare_connection(&app, &cookie, &csrf, &table).await;

    let scheduled = request(
        &app,
        "PUT",
        &format!("/api/connections/{connection_id}/sync/schedule"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({"interval_seconds": 1, "job_type": "incremental"})),
    )
    .await;
    let _ = body_json_status(scheduled, StatusCode::OK).await;

    make_due(&pool, connection_id).await;
    let outcome = scheduler::dispatch_due_schedules(&pool, Utc::now())
        .await
        .expect("dispatch scheduled job");
    assert_eq!(outcome.dispatched.len(), 1);
    let job = queue::claim_next_job(&pool, "worker-E2E", 60, Utc::now())
        .await
        .expect("claim scheduled job")
        .expect("claimed job");
    assert_eq!(job.connection_id, connection_id);
    assert_eq!(job.job_type, "incremental");

    let state = worker_state(&pool, &fixture);
    let result = queue::process_job(&pool, &state, &job, "worker-E2E", 60).await;
    assert!(!result.requeued);

    let (status, locked_by): (String, Option<String>) =
        sqlx::query_as("SELECT status, locked_by FROM sync_jobs WHERE id = $1")
            .bind(job.id)
            .fetch_one(&pool)
            .await
            .expect("read job result");
    assert_eq!(status, "done");
    assert_eq!(locked_by, None);

    let (run_status, trigger): (String, Option<String>) =
        sqlx::query_as("SELECT status, trigger FROM sync_runs WHERE job_id = $1")
            .bind(job.id)
            .fetch_one(&pool)
            .await
            .expect("read scheduled run");
    assert_eq!(run_status, "success");
    assert_eq!(trigger.as_deref(), Some("scheduled"));

    let audit_trigger: Option<String> = sqlx::query_scalar(
        r#"
        SELECT details->>'trigger' FROM audit_logs
        WHERE action = 'sync.run_started' AND actor_type = 'worker'
          AND target_id = $1
        ORDER BY created_at DESC LIMIT 1
        "#,
    )
    .bind(connection_id.to_string())
    .fetch_optional(&pool)
    .await
    .expect("read worker audit");
    assert_eq!(audit_trigger.as_deref(), Some("scheduled"));

    assert_eq!(
        row_info(&pool, &table, "i1").await,
        Some(("One".to_string(), false))
    );
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_missing_schedule_and_state_get_return_null() {
    let _guard = TEST_LOCK.lock().await;
    let fixture = start_mock_graph().await;
    let (app, pool, email) = setup_app(
        format!("http://{}", fixture.addr),
        fixture.graph_base.clone(),
    )
    .await;
    reset_scheduler_state(&pool).await;
    let (cookie, csrf) = login(&app, &email).await;
    let table = unique_table();
    let connection_id = prepare_connection(&app, &cookie, &csrf, &table).await;

    sqlx::query("DELETE FROM sync_schedules WHERE connection_id = $1")
        .bind(connection_id)
        .execute(&pool)
        .await
        .expect("delete schedule");
    sqlx::query("DELETE FROM sync_states WHERE connection_id = $1")
        .bind(connection_id)
        .execute(&pool)
        .await
        .expect("delete state");

    let schedule = request(
        &app,
        "GET",
        &format!("/api/connections/{connection_id}/sync/schedule"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(
        body_json_status(schedule, StatusCode::OK).await,
        Value::Null
    );

    let state = request(
        &app,
        "GET",
        &format!("/api/connections/{connection_id}/sync/state"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(body_json_status(state, StatusCode::OK).await, Value::Null);

    let unknown = Uuid::new_v4();
    for path in ["sync/schedule", "sync/state"] {
        let missing = request(
            &app,
            "GET",
            &format!("/api/connections/{unknown}/{path}"),
            Some(&cookie),
            None,
            None,
        )
        .await;
        let missing = body_json_status(missing, StatusCode::NOT_FOUND).await;
        assert_eq!(missing["error"], "connection_not_found");
    }
}
