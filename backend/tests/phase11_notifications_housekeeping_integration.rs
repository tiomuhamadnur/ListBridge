use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::State;
use axum::http::Request;
use axum::http::StatusCode;
use axum::http::header::{CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::response::Response;
use axum::routing::post;
use axum::{Json, Router};
use listbridge::bootstrap;
use listbridge::db;
use listbridge::health;
use listbridge::housekeeping;
use listbridge::notifications::{self, NotificationWorker};
use listbridge::security::EncryptionKey;
use secrecy::SecretString;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "Phase11-Pass-9xY2!";
const KEY_HEX: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

#[derive(Clone)]
struct WebhookState {
    calls: Arc<AtomicUsize>,
    received: Arc<Mutex<Vec<Value>>>,
}

async fn webhook_handler(
    State(state): State<WebhookState>,
    Json(payload): Json<Value>,
) -> StatusCode {
    let call = state.calls.fetch_add(1, Ordering::SeqCst) + 1;
    state.received.lock().expect("received").push(payload);
    if call == 1 {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::OK
    }
}

async fn start_webhook() -> (SocketAddr, WebhookState) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind webhook");
    let addr = listener.local_addr().expect("webhook addr");
    let state = WebhookState {
        calls: Arc::new(AtomicUsize::new(0)),
        received: Arc::new(Mutex::new(Vec::new())),
    };
    let app = Router::new()
        .route("/hook", post(webhook_handler))
        .with_state(state.clone());
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve webhook");
    });
    (addr, state)
}

async fn setup_app() -> (Router, PgPool, String, Arc<EncryptionKey>) {
    let database_url =
        SecretString::from(std::env::var("DATABASE_URL").expect("DATABASE_URL is required"));
    let pool = db::connect(&database_url).await.expect("connect database");
    db::migrate(&pool).await.expect("run migrations");
    let suffix = Uuid::new_v4();
    let email = format!("phase11-super-{suffix}@example.test");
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
        Arc::clone(&key),
        None,
        None,
        "https://login.microsoftonline.com".to_string(),
    );
    (app, pool, email, key)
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
async fn notifications_retry_dedupe_and_housekeeping_preserve_sync_data() {
    let (webhook_addr, webhook_state) = start_webhook().await;
    let (app, pool, email, key) = setup_app().await;
    let (cookie, csrf) = login(&app, &email).await;
    let channel_name = format!("phase11-webhook-{}", Uuid::new_v4());

    let created = request(
        &app,
        "POST",
        "/api/notifications/channels",
        Some(&cookie),
        Some(&csrf),
        Some(json!({
            "name": channel_name,
            "channel_type": "webhook",
            "config": {"url": format!("http://{webhook_addr}/hook")}
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let channel_id = body_json(created).await["id"]
        .as_str()
        .expect("channel id")
        .to_string();

    let disabled = request(
        &app,
        "POST",
        "/api/notifications/channels",
        Some(&cookie),
        Some(&csrf),
        Some(json!({
            "name": format!("phase11-disabled-{}", Uuid::new_v4()),
            "channel_type": "webhook",
            "is_enabled": false,
            "config": {"url": format!("http://{webhook_addr}/hook")}
        })),
    )
    .await;
    assert_eq!(disabled.status(), StatusCode::CREATED);

    let connection_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO sharepoint_connections (name, site_url, list_id, tenant_id, client_id)
        VALUES ($1, 'https://contoso.sharepoint.com/sites/Ops', 'Items', 'fixture-tenant', 'fixture-client')
        RETURNING id
        "#,
    )
    .bind(format!("phase11-connection-{}", Uuid::new_v4()))
    .fetch_one(&pool)
    .await
    .expect("create connection");
    let run_id = Uuid::new_v4();
    let mut conn = pool.acquire().await.expect("acquire");
    let first = notifications::enqueue_sync_event(
        &mut conn,
        connection_id,
        run_id,
        "sync.failed",
        "error",
        Some("graph_error"),
    )
    .await
    .expect("enqueue failed event");
    let duplicate = notifications::enqueue_sync_event(
        &mut conn,
        connection_id,
        run_id,
        "sync.failed",
        "error",
        Some("graph_error"),
    )
    .await
    .expect("enqueue duplicate");
    let recovered = notifications::enqueue_sync_event(
        &mut conn,
        connection_id,
        run_id,
        "sync.recovered",
        "info",
        None,
    )
    .await
    .expect("enqueue recovery");
    assert_eq!(first, 1);
    assert_eq!(duplicate, 0);
    assert_eq!(recovered, 1);
    drop(conn);

    let worker = NotificationWorker {
        pool: pool.clone(),
        encryption_key: key,
    };
    assert_eq!(
        notifications::process_due(&worker, 10)
            .await
            .expect("process notifications"),
        2
    );
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notification_events WHERE status = 'pending' AND last_error = 'webhook_http_500'",
    )
    .fetch_one(&pool)
    .await
    .expect("count pending");
    assert_eq!(pending, 1);
    sqlx::query("UPDATE notification_events SET next_attempt_at = now() WHERE status = 'pending'")
        .execute(&pool)
        .await
        .expect("make retry due");
    assert_eq!(
        notifications::process_due(&worker, 10)
            .await
            .expect("retry notification"),
        1
    );
    let sent: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notification_events WHERE status = 'sent'")
            .fetch_one(&pool)
            .await
            .expect("count sent");
    assert_eq!(sent, 2);
    let received = webhook_state.received.lock().expect("received").clone();
    let event_types: Vec<&str> = received
        .iter()
        .filter_map(|payload| payload["event_type"].as_str())
        .collect();
    assert!(event_types.contains(&"sync.failed"));
    assert!(event_types.contains(&"sync.recovered"));
    assert_eq!(webhook_state.calls.load(Ordering::SeqCst), 3);

    let tested = request(
        &app,
        "POST",
        &format!("/api/notifications/channels/{channel_id}/test"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    assert_eq!(tested.status(), StatusCode::OK);
    assert_eq!(
        notifications::process_due(&worker, 10)
            .await
            .expect("send test notification"),
        1
    );

    let retention = request(
        &app,
        "PUT",
        "/api/settings/retention",
        Some(&cookie),
        Some(&csrf),
        Some(json!({
            "audit_days": 1,
            "notification_days": 1,
            "sync_days": 1,
            "session_days": 1
        })),
    )
    .await;
    assert_eq!(retention.status(), StatusCode::OK);

    let keep_table = format!("sp_phase11_keep_{}", Uuid::new_v4().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "CREATE TABLE \"{keep_table}\" (id integer PRIMARY KEY, note text); INSERT INTO \"{keep_table}\" VALUES (1, 'keep me')"
    )))
    .execute(&pool)
    .await
    .expect("create target table");

    sqlx::query("INSERT INTO audit_logs (action, created_at) VALUES ('phase11.old', now() - interval '10 days')")
        .execute(&pool)
        .await
        .expect("old audit");
    sqlx::query(
        "INSERT INTO notification_events (event_type, payload, status, created_at) VALUES ('phase11.old', '{}'::jsonb, 'sent', now() - interval '10 days')",
    )
    .execute(&pool)
    .await
    .expect("old sent event");
    sqlx::query(
        "INSERT INTO notification_events (event_type, payload, status, created_at) VALUES ('phase11.pending', '{}'::jsonb, 'pending', now() - interval '10 days')",
    )
    .execute(&pool)
    .await
    .expect("old pending event");
    let old_run: Uuid = sqlx::query_scalar(
        "INSERT INTO sync_runs (connection_id, status, started_at, created_at, finished_at) VALUES ($1, 'success', now() - interval '10 days', now() - interval '10 days', now() - interval '10 days') RETURNING id",
    )
    .bind(connection_id)
    .fetch_one(&pool)
    .await
    .expect("old sync run");
    let stale_run: Uuid = sqlx::query_scalar(
        "INSERT INTO sync_runs (connection_id, status, started_at, created_at, heartbeat_at) VALUES ($1, 'running', now() - interval '7 hours', now() - interval '7 hours', now() - interval '7 hours') RETURNING id",
    )
    .bind(connection_id)
    .fetch_one(&pool)
    .await
    .expect("stale running run");
    let old_job: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO sync_jobs (connection_id, job_type, status, payload, created_at, updated_at, finished_at)
        VALUES ($1, 'incremental', 'done', '{}'::jsonb, now() - interval '10 days', now() - interval '10 days', now() - interval '10 days')
        RETURNING id
        "#,
    )
    .bind(connection_id)
    .fetch_one(&pool)
    .await
    .expect("old sync job");
    sqlx::query(
        "INSERT INTO schema_changes (connection_id, target_schema, target_table, operation, created_at) VALUES ($1, 'public', 'items', 'add_column', now() - interval '10 days')",
    )
    .bind(connection_id)
    .execute(&pool)
    .await
    .expect("old schema change");
    sqlx::query(
        "INSERT INTO system_logs (created_at, level, source, component, message) VALUES (now() - interval '20 days', 'info', 'worker', 'phase11', 'old system log')",
    )
    .execute(&pool)
    .await
    .expect("old system log");

    let report = housekeeping::run_housekeeping(&pool, "test", None)
        .await
        .expect("housekeeping")
        .expect("housekeeping report");
    assert!(report.audit_logs_deleted >= 1);
    assert!(report.notification_events_deleted >= 1);
    assert!(report.sync_runs_deleted >= 1);
    assert!(report.sync_jobs_deleted >= 1);
    assert!(report.schema_changes_deleted >= 1);
    assert!(report.system_logs_deleted >= 1);
    assert!(report.stale_runs_failed >= 1);

    let old_audit: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE action = 'phase11.old'")
            .fetch_one(&pool)
            .await
            .expect("count old audit");
    assert_eq!(old_audit, 0);
    let old_sent: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notification_events WHERE event_type = 'phase11.old'",
    )
    .fetch_one(&pool)
    .await
    .expect("count old sent");
    assert_eq!(old_sent, 0);
    let pending_kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notification_events WHERE event_type = 'phase11.pending'",
    )
    .fetch_one(&pool)
    .await
    .expect("count pending");
    assert_eq!(pending_kept, 1);
    let run_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sync_runs WHERE id = $1)")
            .bind(old_run)
            .fetch_one(&pool)
            .await
            .expect("check old run");
    assert!(!run_exists);
    let job_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sync_jobs WHERE id = $1)")
            .bind(old_job)
            .fetch_one(&pool)
            .await
            .expect("check old job");
    assert!(!job_exists);
    let schema_changes: i64 =
        sqlx::query_scalar("SELECT count(*) FROM schema_changes WHERE connection_id = $1")
            .bind(connection_id)
            .fetch_one(&pool)
            .await
            .expect("count schema changes");
    assert_eq!(schema_changes, 0);
    let (stale_status, stale_error): (String, Option<String>) =
        sqlx::query_as("SELECT status, error_code FROM sync_runs WHERE id = $1")
            .bind(stale_run)
            .fetch_one(&pool)
            .await
            .expect("check stale run");
    assert_eq!(stale_status, "failed");
    assert_eq!(stale_error.as_deref(), Some("abandoned"));
    let kept_rows: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM \"{keep_table}\""
    )))
    .fetch_one(&pool)
    .await
    .expect("target table rows");
    assert_eq!(kept_rows, 1);
    let housekeeping_audit: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'housekeeping.completed'",
    )
    .fetch_one(&pool)
    .await
    .expect("housekeeping audit");
    assert!(housekeeping_audit >= 1);

    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP TABLE \"{keep_table}\"")))
        .execute(&pool)
        .await
        .expect("drop target table");
}
