use axum::Json;
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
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
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "Integration-Pass-9xY2";
const FIXTURE_PASSWORD: &str = "Fixture-Graph-Pass!9x";
const KEY_HEX: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const SITE_URL: &str = "https://contoso.sharepoint.com/sites/Ops";

struct SchemaFixture {
    addr: SocketAddr,
    columns: Arc<Mutex<Vec<Value>>>,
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

async fn start_mock_graph(columns: Vec<Value>) -> SchemaFixture {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock graph");
    let addr = listener.local_addr().expect("mock graph addr");
    let columns = Arc::new(Mutex::new(columns));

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

    let columns_handler = Arc::clone(&columns);
    let columns_route = move || {
        let columns = Arc::clone(&columns_handler);
        async move {
            let value = columns.lock().expect("lock columns").clone();
            Json(json!({"value": value}))
        }
    };

    let app = Router::new()
        .route("/{tenant}/oauth2/v2.0/token", post(token_route))
        .route(
            "/v1.0/sites/contoso.sharepoint.com:/sites/Ops",
            get(site_route),
        )
        .route("/v1.0/sites/site1/lists/{list}", get(list_route))
        .route("/v1.0/sites/site1/lists/list1/columns", get(columns_route));
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve mock graph");
    });

    SchemaFixture { addr, columns }
}

fn set_columns(fixture: &SchemaFixture, columns: Vec<Value>) {
    *fixture.columns.lock().expect("lock columns") = columns;
}

async fn setup_app(authority: String, graph_base: String) -> (Router, PgPool, String) {
    let database_url =
        SecretString::from(std::env::var("DATABASE_URL").expect("DATABASE_URL is required"));
    let pool = db::connect(&database_url).await.expect("connect database");
    db::migrate(&pool).await.expect("run migrations");
    let suffix = Uuid::new_v4();
    let super_email = format!("phase6-super-{suffix}@example.test");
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

async fn create_connection(app: &Router, cookie: &str, csrf: &str) -> Uuid {
    let response = request(
        app,
        "POST",
        "/api/connections",
        Some(cookie),
        Some(csrf),
        Some(json!({
            "name": format!("phase6-{}", Uuid::new_v4()),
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
    Uuid::parse_str(&id).expect("uuid")
}

fn unique_table() -> String {
    format!("sp_phase6_{}", Uuid::new_v4().simple())
}

async fn column_data_type(pool: &PgPool, table: &str, column: &str) -> Option<String> {
    sqlx::query_scalar(
        r#"
        SELECT data_type
        FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = $1 AND column_name = $2
        "#,
    )
    .bind(table)
    .bind(column)
    .fetch_optional(pool)
    .await
    .expect("inspect column")
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_schema_apply_add_rename_and_drop_with_validated_metadata() {
    let fixture = start_mock_graph(vec![
        column("Title", "text"),
        column("Count", "number"),
        column("select", "text"),
        column("Asset Tag", "text"),
        column("Asset  Tag", "text"),
    ])
    .await;
    let authority = format!("http://{}", fixture.addr);
    let graph_base = format!("http://{}/v1.0", fixture.addr);
    let (app, pool, email) = setup_app(authority, graph_base).await;
    let (cookie, csrf) = login(&app, &email).await;
    let id = create_connection(&app, &cookie, &csrf).await;

    let initial = body_json(
        request(
            &app,
            "GET",
            &format!("/api/connections/{id}/schema"),
            Some(&cookie),
            None,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(initial["target_schema"], "public");
    assert_eq!(initial["target_table"], "sp_items");
    assert_eq!(initial["create_table"], true);
    assert_eq!(initial["metadata_complete"], true);
    assert_eq!(initial["version"], 1);
    let names: Vec<&str> = initial["columns"]
        .as_array()
        .expect("columns")
        .iter()
        .map(|item| item["target_column_name"].as_str().expect("name"))
        .collect();
    assert_eq!(
        names,
        vec!["title", "count", "col_select", "asset_tag", "asset_tag_2"]
    );

    let injection = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/schema/preview"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({"target_table": "sp_items\"; DROP TABLE users; --"})),
    )
    .await;
    assert_eq!(injection.status(), StatusCode::BAD_REQUEST);
    assert_eq!(body_json(injection).await["error"], "invalid_identifier");

    let unsafe_override = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/schema/preview"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({
            "overrides": [{
                "graph_field_name": "Count",
                "target_type": "BIGINT"
            }]
        })),
    )
    .await;
    assert_eq!(unsafe_override.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        body_json(unsafe_override).await["error"],
        "unsafe_type_change"
    );

    let system_override = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/schema/preview"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({
            "overrides": [{
                "graph_field_name": "Title",
                "target_column_name": "created_at"
            }]
        })),
    )
    .await;
    assert_eq!(system_override.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        body_json(system_override).await["error"],
        "invalid_identifier"
    );

    let table = unique_table();
    let applied = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/schema/apply"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({
            "target_table": table,
            "overrides": [{
                "graph_field_name": "Title",
                "target_column_name": "item_title"
            }]
        })),
    )
    .await;
    assert_eq!(applied.status(), StatusCode::OK);
    let applied = body_json(applied).await;
    assert_eq!(applied["version"], 1);
    assert_eq!(applied["create_table"], true);
    assert_eq!(applied["ddl"][0]["operation"], "create_table");

    let total_columns: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = $1
        "#,
    )
    .bind(&table)
    .fetch_one(&pool)
    .await
    .expect("count columns");
    assert_eq!(total_columns, 10);

    let validated: bool = sqlx::query_scalar(
        "SELECT last_validated_at IS NOT NULL FROM schema_mappings WHERE connection_id = $1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .expect("validated metadata");
    assert!(validated);
    let metadata_count: i32 = sqlx::query_scalar(
        "SELECT metadata_column_count FROM schema_mappings WHERE connection_id = $1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .expect("metadata count");
    assert_eq!(metadata_count, 5);

    let current = body_json(
        request(
            &app,
            "GET",
            &format!("/api/connections/{id}/schema"),
            Some(&cookie),
            None,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(current["target_table"], table, "body: {current}");
    assert_eq!(current["create_table"], false);
    assert_eq!(current["version"], 2);
    assert!(current["ddl"].as_array().expect("ddl").is_empty());

    set_columns(
        &fixture,
        vec![
            column("Title", "text"),
            column("Count", "number"),
            column("Asset Tag", "text"),
            column("Asset  Tag", "text"),
            column("New Field", "dateTime"),
        ],
    );

    let evolved_response = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/schema/apply"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({
            "target_table": table,
            "overrides": [
                {"graph_field_name": "Title", "target_column_name": "item_title"},
                {"graph_field_name": "Count", "target_type": "TEXT"}
            ]
        })),
    )
    .await;
    let evolved_status = evolved_response.status();
    let raw_evolved = body_bytes(evolved_response).await;
    assert_eq!(
        evolved_status,
        StatusCode::OK,
        "body: {}",
        String::from_utf8_lossy(&raw_evolved)
    );
    let evolved: Value = serde_json::from_slice(&raw_evolved).expect("parse evolved");
    assert_eq!(evolved["version"], 2);
    let actions: Vec<&str> = evolved["columns"]
        .as_array()
        .expect("columns")
        .iter()
        .map(|item| item["action"].as_str().expect("action"))
        .collect();
    assert!(actions.contains(&"type_change"));
    assert!(actions.contains(&"add"));
    assert!(actions.contains(&"drop"));

    assert_eq!(
        column_data_type(&pool, &table, "item_title")
            .await
            .as_deref(),
        Some("text")
    );
    assert_eq!(
        column_data_type(&pool, &table, "count").await.as_deref(),
        Some("text")
    );
    assert_eq!(
        column_data_type(&pool, &table, "new_field")
            .await
            .as_deref(),
        Some("timestamp with time zone")
    );
    assert_eq!(column_data_type(&pool, &table, "col_select").await, None);

    let drops: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM schema_changes WHERE connection_id = $1 AND operation = 'drop_column' AND metadata_validated = true",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .expect("count drops");
    assert_eq!(drops, 1);
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'schema.applied' AND target_id = $1",
    )
    .bind(id.to_string())
    .fetch_one(&pool)
    .await
    .expect("count audits");
    assert_eq!(audits, 2);

    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO \"{table}\" (sharepoint_item_id, item_title, count, new_field) VALUES ('1','alpha','2',now()), ('2','beta','5',now()), ('3','Alpha two','5',NULL)"
    )))
    .execute(&pool)
    .await
    .expect("insert target rows");

    let data = body_json(
        request(
            &app,
            "GET",
            &format!("/api/connections/{id}/data?limit=2&sort=item_title&direction=asc"),
            Some(&cookie),
            None,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(data["target_table"], table);
    assert_eq!(data["total"], 3);
    assert_eq!(data["rows"].as_array().expect("rows").len(), 2);
    assert_eq!(data["direction"], "asc");

    let searched = body_json(
        request(
            &app,
            "GET",
            &format!("/api/connections/{id}/data?search=beta"),
            Some(&cookie),
            None,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(searched["total"], 1);

    let filters = json!([{"column":"count","op":"eq","value":"5"}]).to_string();
    let encoded: String = url::form_urlencoded::byte_serialize(filters.as_bytes()).collect();
    let filtered = body_json(
        request(
            &app,
            "GET",
            &format!("/api/connections/{id}/data?filters={encoded}"),
            Some(&cookie),
            None,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(filtered["total"], 2);

    let bad_filter =
        json!([{"column":"item_title\"; DROP TABLE users; --","op":"eq","value":"x"}]).to_string();
    let encoded: String = url::form_urlencoded::byte_serialize(bad_filter.as_bytes()).collect();
    let rejected = request(
        &app,
        "GET",
        &format!("/api/connections/{id}/data?filters={encoded}"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    assert_eq!(body_json(rejected).await["error"], "invalid_filter_column");

    let no_csrf = request(
        &app,
        "DELETE",
        &format!("/api/connections/{id}"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

    let deleted = request(
        &app,
        "DELETE",
        &format!("/api/connections/{id}"),
        Some(&cookie),
        Some(&csrf),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::OK);
    let deleted = body_json(deleted).await;
    assert_eq!(deleted["ok"], true);
    assert_eq!(
        deleted["dropped_tables"][0],
        format!("\"public\".\"{table}\"")
    );

    let table_exists: Option<String> = sqlx::query_scalar("SELECT to_regclass($1)::text")
        .bind(format!("public.{table}"))
        .fetch_one(&pool)
        .await
        .expect("check table");
    assert_eq!(table_exists, None);
    let connection_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sharepoint_connections WHERE id = $1)")
            .bind(id)
            .fetch_one(&pool)
            .await
            .expect("check connection");
    assert!(!connection_exists);
    let mapping_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM schema_mappings WHERE connection_id = $1)")
            .bind(id)
            .fetch_one(&pool)
            .await
            .expect("check mapping");
    assert!(!mapping_exists);
    let delete_audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'connections.deleted' AND target_id = $1",
    )
    .bind(id.to_string())
    .fetch_one(&pool)
    .await
    .expect("count delete audits");
    assert_eq!(delete_audits, 1);
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a PostgreSQL database"]
async fn fixture_schema_rejects_unmapped_columns_and_unvalidated_metadata() {
    let fixture = start_mock_graph(vec![column("Title", "text"), column("Count", "number")]).await;
    let authority = format!("http://{}", fixture.addr);
    let graph_base = format!("http://{}/v1.0", fixture.addr);
    let (app, pool, email) = setup_app(authority, graph_base).await;
    let (cookie, csrf) = login(&app, &email).await;
    let id = create_connection(&app, &cookie, &csrf).await;
    let table = unique_table();

    let applied = request(
        &app,
        "POST",
        &format!("/api/connections/{id}/schema/apply"),
        Some(&cookie),
        Some(&csrf),
        Some(json!({"target_table": table})),
    )
    .await;
    assert_eq!(applied.status(), StatusCode::OK);

    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "ALTER TABLE \"{table}\" ADD COLUMN \"rogue\" TEXT"
    )))
    .execute(&pool)
    .await
    .expect("add unmapped column");

    let conflict = body_json(
        request(
            &app,
            "POST",
            &format!("/api/connections/{id}/schema/preview"),
            Some(&cookie),
            Some(&csrf),
            Some(json!({})),
        )
        .await,
    )
    .await;
    assert_eq!(conflict["error"], "column_conflict");

    sqlx::query("UPDATE schema_mappings SET last_validated_at = NULL WHERE connection_id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .expect("clear validation");
    let drift = body_json(
        request(
            &app,
            "POST",
            &format!("/api/connections/{id}/schema/preview"),
            Some(&cookie),
            Some(&csrf),
            Some(json!({})),
        )
        .await,
    )
    .await;
    assert_eq!(drift["error"], "schema_drift");

    sqlx::query("UPDATE schema_mappings SET last_validated_at = now() WHERE connection_id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .expect("restore validation");
    let unsafe_change = body_json(
        request(
            &app,
            "POST",
            &format!("/api/connections/{id}/schema/preview"),
            Some(&cookie),
            Some(&csrf),
            Some(json!({
                "overrides": [{
                    "graph_field_name": "Count",
                    "target_type": "BIGINT"
                }]
            })),
        )
        .await,
    )
    .await;
    assert_eq!(unsafe_change["error"], "unsafe_type_change");

    let internal_table = body_json(
        request(
            &app,
            "POST",
            &format!("/api/connections/{id}/schema/preview"),
            Some(&cookie),
            Some(&csrf),
            Some(json!({"target_table": "users"})),
        )
        .await,
    )
    .await;
    assert_eq!(internal_table["error"], "invalid_identifier");

    assert_eq!(
        column_data_type(&pool, &table, "rogue").await.as_deref(),
        Some("text")
    );
    assert_eq!(
        column_data_type(&pool, &table, "count").await.as_deref(),
        Some("numeric")
    );
}
