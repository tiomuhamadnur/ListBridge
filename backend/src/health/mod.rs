use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use serde_json::json;
use sqlx::PgPool;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

use crate::admin;
use crate::audit;
use crate::auth::{self, AuthState};
use crate::backup;
use crate::connections;
use crate::data;
use crate::housekeeping;
use crate::notifications;
use crate::release;
use crate::schema;
use crate::security::EncryptionKey;
use crate::sync;

pub async fn live() -> &'static str {
    "ok"
}

pub async fn ready(State(state): State<AuthState>) -> impl IntoResponse {
    match sqlx::query("SELECT 1").fetch_one(&state.pool).await {
        Ok(_) => (
            StatusCode::OK,
            Json(json!({"status": "ready", "database": "ok"})),
        ),
        Err(error) => {
            tracing::warn!(error = %error, "database readiness check failed");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"status": "unavailable", "database": "error"})),
            )
        }
    }
}

pub async fn api_not_found() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, Json(json!({"error": "not found"})))
}

#[allow(clippy::too_many_arguments)]
pub fn routes(
    pool: PgPool,
    static_dir: PathBuf,
    session_ttl_hours: i64,
    cookie_secure: bool,
    cors_allowed_origins: Vec<String>,
    encryption_key: Arc<EncryptionKey>,
    graph_tenant_id: Option<String>,
    graph_client_id: Option<String>,
    graph_authority: String,
) -> Router {
    routes_with_graph_base(
        pool,
        static_dir,
        session_ttl_hours,
        cookie_secure,
        cors_allowed_origins,
        encryption_key,
        graph_tenant_id,
        graph_client_id,
        graph_authority,
        crate::graph::DEFAULT_GRAPH_BASE.to_string(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn routes_with_graph_base(
    pool: PgPool,
    static_dir: PathBuf,
    session_ttl_hours: i64,
    cookie_secure: bool,
    cors_allowed_origins: Vec<String>,
    encryption_key: Arc<EncryptionKey>,
    graph_tenant_id: Option<String>,
    graph_client_id: Option<String>,
    graph_authority: String,
    graph_base_url: String,
) -> Router {
    let index = static_dir.join("index.html");
    let static_files = ServeDir::new(&static_dir).fallback(ServeFile::new(index));
    let state = AuthState {
        pool,
        session_ttl_hours,
        cookie_secure,
        encryption_key,
        graph_tenant_id,
        graph_client_id,
        graph_authority,
        graph_base_url,
    };
    let allowed_origins = cors_allowed_origins
        .iter()
        .map(|origin| HeaderValue::from_str(origin).expect("validated CORS origin"))
        .collect::<Vec<_>>();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(allowed_origins))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            HeaderName::from_static("x-csrf-token"),
        ])
        .allow_credentials(true);

    Router::new()
        .route("/api/health/live", get(live))
        .route("/api/health/ready", get(ready))
        .route("/api/{*path}", get(api_not_found))
        .merge(auth::routes())
        .merge(admin::routes())
        .merge(audit::routes())
        .merge(backup::routes())
        .merge(connections::routes())
        .merge(data::routes())
        .merge(notifications::routes())
        .merge(housekeeping::routes())
        .merge(release::routes())
        .merge(schema::routes())
        .merge(sync::routes())
        .with_state(state)
        .layer(cors)
        .fallback_service(static_files)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::routes;
    use axum::body::Body;
    use axum::http::Request;
    use secrecy::SecretString;
    use sqlx::postgres::PgPoolOptions;
    use tower::ServiceExt;

    use crate::security::EncryptionKey;

    const KEY_HEX: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    #[tokio::test]
    async fn live_endpoint_returns_ok() {
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://listbridge@localhost:5432/listbridge")
            .expect("lazy pool");
        let key = EncryptionKey::from_secret(&SecretString::from(KEY_HEX.to_string()), "v1")
            .expect("test key");
        let app = routes(
            pool,
            std::path::PathBuf::from("frontend/dist"),
            12,
            false,
            vec!["http://localhost:8080".to_string()],
            Arc::new(key),
            None,
            None,
            "https://login.microsoftonline.com".to_string(),
        );

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/api/health/live")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("response");

        assert_eq!(response.status(), 200);
    }
}
