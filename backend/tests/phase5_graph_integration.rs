use axum::Json;
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::Request;
use axum::http::StatusCode;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use listbridge::bootstrap;
use listbridge::db;
use listbridge::graph::{GraphClient, GraphConnector, RopcAuthProvider, RopcConfig};
use listbridge::health;
use listbridge::security::EncryptionKey;
use secrecy::SecretString;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use tower::ServiceExt;
use url::form_urlencoded;
use uuid::Uuid;

const PASSWORD: &str = "Integration-Pass-9xY2";
const FIXTURE_PASSWORD: &str = "Fixture-Graph-Pass!9x";
const KEY_HEX: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const SITE_URL: &str = "https://contoso.sharepoint.com/sites/Ops";

#[derive(Clone, Copy)]
enum TokenMode {
    Success,
    Mfa,
    ConditionalAccess,
}

struct MockFixture {
    addr: SocketAddr,
    token_calls: Arc<AtomicUsize>,
    auth_header_ok: Arc<AtomicBool>,
    token_form: Arc<Mutex<HashMap<String, String>>>,
}

async fn start_mock_graph(mode: TokenMode) -> MockFixture {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock graph");
    let addr = listener.local_addr().expect("mock graph addr");
    let token_calls = Arc::new(AtomicUsize::new(0));
    let auth_header_ok = Arc::new(AtomicBool::new(false));
    let token_form = Arc::new(Mutex::new(HashMap::new()));

    let token_calls_handler = Arc::clone(&token_calls);
    let token_form_handler = Arc::clone(&token_form);
    let token_route = move |body: Bytes| {
        let token_calls = Arc::clone(&token_calls_handler);
        let token_form = Arc::clone(&token_form_handler);
        async move {
            token_calls.fetch_add(1, Ordering::SeqCst);
            let parsed: HashMap<String, String> = form_urlencoded::parse(&body)
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            *token_form.lock().expect("lock token form") = parsed;
            match mode {
                TokenMode::Success => Json(json!({
                    "access_token": "fixture-token",
                    "token_type": "Bearer",
                    "expires_in": 3600
                }))
                .into_response(),
                TokenMode::Mfa => (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "error": "invalid_grant",
                        "error_description": "AADSTS50076: MFA required"
                    })),
                )
                    .into_response(),
                TokenMode::ConditionalAccess => (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "error": "invalid_grant",
                        "error_description": "AADSTS53003: blocked by conditional access"
                    })),
                )
                    .into_response(),
            }
        }
    };

    let auth_header_ok_site = Arc::clone(&auth_header_ok);
    let site_route = move |headers: axum::http::HeaderMap| {
        let auth_header_ok = Arc::clone(&auth_header_ok_site);
        async move {
            if headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok())
                == Some("Bearer fixture-token")
            {
                auth_header_ok.store(true, Ordering::SeqCst);
            }
            Json(json!({
                "id": "site1",
                "name": "Ops",
                "webUrl": SITE_URL
            }))
        }
    };

    let list_route = || async {
        Json(json!({
            "id": "list1",
            "name": "Items",
            "displayName": "Items",
            "webUrl": "https://contoso.sharepoint.com/sites/Ops/Lists/Items"
        }))
    };

    let columns_route = || async {
        Json(json!({
            "value": [
                {"name":"Title","displayName":"Title","readOnly":false,"hidden":false,"text":{}},
                {"name":"Count","displayName":"Count","readOnly":false,"hidden":false,"number":{}}
            ]
        }))
    };

    let items_addr = addr;
    let items_route = move |req: axum::http::Request<Body>| {
        let addr = items_addr;
        async move {
            let query = req.uri().query().unwrap_or_default().to_string();
            if query.contains("skiptoken=page2") {
                return Json(json!({
                    "value": [{"id":"2","fields":{"Title":"second","Count":2},"@odata.etag":"e2"}]
                }));
            }
            Json(json!({
                "value": [{"id":"1","fields":{"Title":"first","Count":1},"@odata.etag":"e1"}],
                "@odata.nextLink": format!("http://{addr}/v1.0/sites/site1/lists/list1/items?$skiptoken=page2")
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

    MockFixture {
        addr,
        token_calls,
        auth_header_ok,
        token_form,
    }
}

async fn setup_app(authority: String, graph_base: String) -> (Router, PgPool, String) {
    let database_url =
        SecretString::from(std::env::var("DATABASE_URL").expect("DATABASE_URL is required"));
    let pool = db::connect(&database_url).await.expect("connect database");
    db::migrate(&pool).await.expect("run migrations");
    let suffix = Uuid::new_v4();
    let super_email = format!("phase5-super-{suffix}@example.test");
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

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_test_connection_preview_and_pagination_prove_auth_list_and_no_duplicates() {
    let fixture = start_mock_graph(TokenMode::Success).await;
    let authority = format!("http://{}", fixture.addr);
    let graph_base = format!("http://{}/v1.0", fixture.addr);
    let (app, _pool, email) = setup_app(authority.clone(), graph_base.clone()).await;
    let (cookie, csrf) = login(&app, &email).await;

    let test_payload = json!({
        "site_url": SITE_URL,
        "list_name": "Items",
        "username": "fixture@example.test",
        "password": FIXTURE_PASSWORD
    });
    let response = request(
        &app,
        "POST",
        "/api/connections/test",
        Some(&cookie),
        Some(&csrf),
        Some(test_payload.clone()),
    )
    .await;
    let raw = body_bytes(response).await;
    let body: Value = serde_json::from_slice(&raw).expect("parse test response");
    assert_eq!(body["ok"], true);
    assert_eq!(body["provider"], "ropc");
    assert_eq!(body["site"]["id"], "site1");
    assert_eq!(body["list"]["id"], "list1");
    assert_eq!(body["column_count"], 2);
    assert!(!String::from_utf8_lossy(&raw).contains(FIXTURE_PASSWORD));
    assert_eq!(fixture.token_calls.load(Ordering::SeqCst), 1);
    assert!(fixture.auth_header_ok.load(Ordering::SeqCst));
    {
        let form = fixture.token_form.lock().expect("lock token form");
        assert_eq!(form.get("grant_type").map(String::as_str), Some("password"));
        assert_eq!(
            form.get("client_id").map(String::as_str),
            Some("fixture-client")
        );
        assert_eq!(
            form.get("username").map(String::as_str),
            Some("fixture@example.test")
        );
        assert_eq!(
            form.get("password").map(String::as_str),
            Some(FIXTURE_PASSWORD)
        );
    }

    let preview_payload = json!({
        "site_url": SITE_URL,
        "list_name": "Items",
        "username": "fixture@example.test",
        "password": FIXTURE_PASSWORD,
        "top": 1
    });
    let response = request(
        &app,
        "POST",
        "/api/connections/preview",
        Some(&cookie),
        Some(&csrf),
        Some(preview_payload),
    )
    .await;
    let raw = body_bytes(response).await;
    let body: Value = serde_json::from_slice(&raw).expect("parse preview response");
    assert_eq!(body["ok"], true);
    assert_eq!(body["columns"].as_array().map(Vec::len), Some(2));
    assert_eq!(body["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(body["items"][0]["id"], "1");
    assert_eq!(body["next_link_present"], true);
    assert!(!String::from_utf8_lossy(&raw).contains(FIXTURE_PASSWORD));
    assert_eq!(fixture.token_calls.load(Ordering::SeqCst), 2);

    let mut cfg = RopcConfig::new(
        "fixture-tenant",
        "fixture-client",
        "fixture@example.test",
        SecretString::from(FIXTURE_PASSWORD.to_string()),
    );
    cfg.authority_base = authority;
    let provider = RopcAuthProvider::new(cfg).expect("ropc provider");
    let client = GraphClient::with_base_url(provider, graph_base).expect("graph client");
    let mut next = None;
    let mut ids = Vec::new();
    loop {
        let page = client
            .list_items_page("site1", "list1", next.as_deref(), 1)
            .await
            .expect("page");
        for item in page.items {
            assert!(!ids.contains(&item.id), "duplicate item {}", item.id);
            ids.push(item.id);
        }
        next = page.next_link;
        if next.is_none() {
            break;
        }
    }
    assert_eq!(ids, vec!["1", "2"]);
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn mfa_and_conditional_access_errors_are_reported_as_blocked() {
    for (mode, expected_kind) in [
        (TokenMode::Mfa, "mfa_required"),
        (TokenMode::ConditionalAccess, "conditional_access_blocked"),
    ] {
        let fixture = start_mock_graph(mode).await;
        let authority = format!("http://{}", fixture.addr);
        let graph_base = format!("http://{}/v1.0", fixture.addr);
        let (app, _pool, email) = setup_app(authority, graph_base).await;
        let (cookie, csrf) = login(&app, &email).await;
        let response = request(
            &app,
            "POST",
            "/api/connections/test",
            Some(&cookie),
            Some(&csrf),
            Some(json!({
                "site_url": SITE_URL,
                "list_name": "Items",
                "username": "fixture@example.test",
                "password": FIXTURE_PASSWORD
            })),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let raw = body_bytes(response).await;
        let body: Value = serde_json::from_slice(&raw).expect("parse error body");
        assert_eq!(body["error"], "graph_error");
        assert_eq!(body["details"]["kind"], expected_kind);
        assert_eq!(body["details"]["actionable"], true);
        assert!(!String::from_utf8_lossy(&raw).contains(FIXTURE_PASSWORD));
        assert!(!String::from_utf8_lossy(&raw).contains("bypass"));
    }
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn create_connection_and_saved_preview_keep_password_encrypted_and_use_env_defaults() {
    let fixture = start_mock_graph(TokenMode::Success).await;
    let authority = format!("http://{}", fixture.addr);
    let graph_base = format!("http://{}/v1.0", fixture.addr);
    let (app, pool, email) = setup_app(authority, graph_base).await;
    let (cookie, csrf) = login(&app, &email).await;

    let create = request(
        &app,
        "POST",
        "/api/connections",
        Some(&cookie),
        Some(&csrf),
        Some(json!({
            "name": "phase5-fixture",
            "site_url": SITE_URL,
            "list_id": "Items",
            "username": "fixture@example.test",
            "password": FIXTURE_PASSWORD
        })),
    )
    .await;
    assert_eq!(create.status(), StatusCode::CREATED);
    let id = body_json(create).await["id"]
        .as_str()
        .expect("id")
        .to_string();
    let uuid = Uuid::parse_str(&id).expect("uuid");

    let mut conn = pool.acquire().await.expect("acquire connection");
    let raw: (Vec<u8>, Vec<u8>, Vec<u8>, String, Option<String>, String) = sqlx::query_as(
        r#"
        SELECT credential_ciphertext, credential_nonce, credential_tag, key_version, tenant_id, client_id
        FROM sharepoint_connections
        WHERE id = $1
        "#,
    )
    .bind(uuid)
    .fetch_one(&mut *conn)
    .await
    .expect("read raw credential columns");
    let mut blob = Vec::new();
    blob.extend_from_slice(&raw.0);
    blob.extend_from_slice(&raw.1);
    blob.extend_from_slice(&raw.2);
    let rendered = String::from_utf8_lossy(&blob);
    assert!(!rendered.contains(FIXTURE_PASSWORD));
    assert!(!rendered.contains("fixture@example.test"));
    assert_eq!(raw.3, "v1");
    assert_eq!(raw.4.as_deref(), Some("fixture-tenant"));
    assert_eq!(raw.5, "fixture-client");

    let response = request(
        &app,
        "GET",
        &format!("/api/connections/{id}/preview"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let raw_body = body_bytes(response).await;
    let body: Value = serde_json::from_slice(&raw_body).expect("parse preview response");
    assert_eq!(body["ok"], true);
    assert_eq!(body["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(body["items"][0]["id"], "1");
    assert_eq!(body["next_link_present"], true);
    assert!(!String::from_utf8_lossy(&raw_body).contains(FIXTURE_PASSWORD));
    assert_eq!(fixture.token_calls.load(Ordering::SeqCst), 1);
    {
        let form = fixture.token_form.lock().expect("lock token form");
        assert_eq!(form.get("grant_type").map(String::as_str), Some("password"));
        assert_eq!(
            form.get("client_id").map(String::as_str),
            Some("fixture-client")
        );
        assert_eq!(
            form.get("username").map(String::as_str),
            Some("fixture@example.test")
        );
        assert_eq!(
            form.get("password").map(String::as_str),
            Some(FIXTURE_PASSWORD)
        );
    }

    sqlx::query("DELETE FROM sharepoint_connections WHERE id = $1")
        .bind(uuid)
        .execute(&mut *conn)
        .await
        .expect("delete connection");
}
