pub mod identifier;
pub mod manager;
pub mod types;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::get, routing::post};
use serde_json::json;
use uuid::Uuid;

use crate::auth::{AppState, AuthUser, require_csrf, require_permission};
use crate::connections::{graph_client_for_connection, graph_error};
use crate::graph::{GraphColumn, GraphConnector, GraphList, GraphSite};
use crate::repositories::connections as repo;

use manager::{PlanRequest, apply_plan, build_plan};

#[derive(Debug)]
pub struct SchemaError {
    pub code: &'static str,
    pub message: String,
    pub status: StatusCode,
}

impl SchemaError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            status: StatusCode::BAD_REQUEST,
        }
    }

    pub fn invalid_identifier(kind: &str, raw: &str) -> Self {
        Self::new(
            "invalid_identifier",
            format!("unsafe or invalid {kind} identifier '{raw}'"),
        )
    }

    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            status: StatusCode::CONFLICT,
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            code: "schema_internal_error",
            message: message.into(),
            status: StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for SchemaError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({"error": self.code, "message": self.message})),
        )
            .into_response()
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/connections/{id}/schema", get(get_schema))
        .route("/api/connections/{id}/schema/preview", post(preview_schema))
        .route("/api/connections/{id}/schema/apply", post(apply_schema))
}

pub(crate) struct MetadataContext {
    pub(crate) connection: repo::ConnectionSummary,
    pub(crate) encrypted: crate::security::EncryptedCredential,
    pub(crate) site: GraphSite,
    pub(crate) list: GraphList,
    pub(crate) columns: Vec<GraphColumn>,
}

pub(crate) async fn load_context(state: &AppState, id: Uuid) -> Result<MetadataContext, Response> {
    let mut conn = state
        .pool
        .acquire()
        .await
        .map_err(|_| SchemaError::internal("database unavailable").into_response())?;
    let Some(connection) = repo::get(&mut conn, id)
        .await
        .map_err(|_| SchemaError::internal("failed to load connection").into_response())?
    else {
        return Err((StatusCode::NOT_FOUND, Json(json!({"error": "not_found"}))).into_response());
    };
    let Some(encrypted) = repo::load_credential(&mut conn, id)
        .await
        .map_err(|_| SchemaError::internal("failed to load credential").into_response())?
    else {
        return Err(SchemaError::new(
            "connection_has_no_credential",
            "connection has no stored credential",
        )
        .into_response());
    };
    drop(conn);

    let client = graph_client_for_connection(state, &encrypted).await?;
    let site = client
        .resolve_site(&connection.site_url)
        .await
        .map_err(graph_error)?;
    let list = client
        .resolve_list(&site.id, &connection.list_id)
        .await
        .map_err(graph_error)?;
    let columns = client
        .list_columns(&site.id, &list.id)
        .await
        .map_err(graph_error)?;
    Ok(MetadataContext {
        connection,
        encrypted,
        site,
        list,
        columns,
    })
}

async fn get_schema(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(resp) = require_permission(&user, "schema.manage") {
        return resp;
    }
    let context = match load_context(&state, id).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let mut conn = match state.pool.acquire().await {
        Ok(c) => c,
        Err(_) => return SchemaError::internal("database unavailable").into_response(),
    };
    let list_name = context
        .list
        .display_name
        .as_deref()
        .or(context.list.name.as_deref())
        .unwrap_or(&context.connection.list_id);
    match build_plan(
        &mut conn,
        id,
        list_name,
        &context.columns,
        &PlanRequest::default(),
    )
    .await
    {
        Ok(plan) => Json(plan).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn preview_schema(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(request): Json<PlanRequest>,
) -> Response {
    if let Err(resp) = require_permission(&user, "schema.manage") {
        return resp;
    }
    if let Err(resp) = require_csrf(&headers, &user) {
        return resp;
    }
    let context = match load_context(&state, id).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let mut conn = match state.pool.acquire().await {
        Ok(c) => c,
        Err(_) => return SchemaError::internal("database unavailable").into_response(),
    };
    let list_name = context
        .list
        .display_name
        .as_deref()
        .or(context.list.name.as_deref())
        .unwrap_or(&context.connection.list_id);
    match build_plan(&mut conn, id, list_name, &context.columns, &request).await {
        Ok(plan) => Json(plan).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn apply_schema(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(request): Json<PlanRequest>,
) -> Response {
    if let Err(resp) = require_permission(&user, "schema.manage") {
        return resp;
    }
    if let Err(resp) = require_csrf(&headers, &user) {
        return resp;
    }
    let context = match load_context(&state, id).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return SchemaError::internal("database unavailable").into_response(),
    };
    let list_name = context
        .list
        .display_name
        .as_deref()
        .or(context.list.name.as_deref())
        .unwrap_or(&context.connection.list_id);
    let plan = match build_plan(&mut tx, id, list_name, &context.columns, &request).await {
        Ok(plan) => plan,
        Err(err) => return err.into_response(),
    };
    if let Err(err) = apply_plan(&mut tx, &plan, user.id).await {
        return err.into_response();
    }
    match tx.commit().await {
        Ok(()) => Json(plan).into_response(),
        Err(_) => SchemaError::internal("failed to commit schema changes").into_response(),
    }
}
