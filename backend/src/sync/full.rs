use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::graph::{GraphConnector, GraphListItem};
use crate::repositories::audit;
use crate::repositories::sync as sync_repo;
use crate::schema::MetadataContext;
use crate::schema::identifier::{
    qualified_table, quote_ident, validate_column_name, validate_schema_name, validate_table_name,
};
use crate::schema::types::validate_target_type;

pub const DEFAULT_PAGE_SIZE: u32 = 100;
pub const MAX_PAGE_SIZE: u32 = 200;
pub const DEFAULT_BATCH_SIZE: usize = 50;
pub const MAX_BATCH_SIZE: usize = 200;
pub const MAX_PAGES: usize = 10_000;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct FullSyncOptions {
    pub page_size: Option<u32>,
    pub batch_size: Option<usize>,
}

impl FullSyncOptions {
    pub fn bounded(&self) -> (u32, usize) {
        let page_size = self
            .page_size
            .unwrap_or(DEFAULT_PAGE_SIZE)
            .clamp(1, MAX_PAGE_SIZE);
        let batch_size = self
            .batch_size
            .unwrap_or(DEFAULT_BATCH_SIZE)
            .clamp(1, MAX_BATCH_SIZE);
        (page_size, batch_size)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FullSyncStats {
    pub items_read: usize,
    pub items_inserted: usize,
    pub items_updated: usize,
    pub items_deleted: usize,
    pub items_skipped: usize,
    pub pages_read: usize,
    pub batches_applied: usize,
    #[serde(default)]
    pub retry_count: usize,
    #[serde(default)]
    pub throttling_count: usize,
}

impl FullSyncStats {
    pub fn items_written(&self) -> usize {
        self.items_inserted + self.items_updated
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullSyncResult {
    pub run_id: Uuid,
    pub status: &'static str,
    pub connection_id: Uuid,
    #[serde(flatten)]
    pub stats: FullSyncStats,
}

#[derive(Debug, Clone, Copy)]
pub struct RunOrigin {
    pub actor_user_id: Option<Uuid>,
    pub trigger: &'static str,
    pub job_id: Option<Uuid>,
}

impl RunOrigin {
    pub fn manual(user_id: Uuid) -> Self {
        Self {
            actor_user_id: Some(user_id),
            trigger: "manual",
            job_id: None,
        }
    }

    pub fn scheduled(job_id: Uuid) -> Self {
        Self {
            actor_user_id: None,
            trigger: "scheduled",
            job_id: Some(job_id),
        }
    }
}

#[derive(Debug)]
pub struct SyncError {
    pub code: &'static str,
    pub message: String,
    pub status: axum::http::StatusCode,
    pub retry_after_seconds: Option<u64>,
}

impl SyncError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            status: axum::http::StatusCode::BAD_REQUEST,
            retry_after_seconds: None,
        }
    }

    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            status: axum::http::StatusCode::CONFLICT,
            retry_after_seconds: None,
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            code: "sync_internal_error",
            message: message.into(),
            status: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            retry_after_seconds: None,
        }
    }
}

impl From<crate::schema::SchemaError> for SyncError {
    fn from(error: crate::schema::SchemaError) -> Self {
        Self {
            code: error.code,
            message: error.message,
            status: error.status,
            retry_after_seconds: None,
        }
    }
}

impl From<sqlx::Error> for SyncError {
    fn from(error: sqlx::Error) -> Self {
        tracing::warn!(error = %error, "sync database error");
        Self::internal("synchronization database operation failed")
    }
}

impl axum::response::IntoResponse for SyncError {
    fn into_response(self) -> axum::response::Response {
        (
            self.status,
            axum::Json(json!({"error": self.code, "message": self.message})),
        )
            .into_response()
    }
}

#[derive(Debug, Clone)]
pub(super) struct MappedColumn {
    pub(super) graph_field_name: String,
    pub(super) target_column_name: String,
    pub(super) target_type: String,
}

#[derive(Debug, Clone)]
pub(super) struct TargetMapping {
    pub(super) schema: String,
    pub(super) table: String,
    pub(super) version: i32,
    pub(super) columns: Vec<MappedColumn>,
}

#[derive(Debug, Clone)]
pub(super) enum BoundValue {
    Text(String),
    Bool(bool),
    BigInt(i64),
    Numeric(String),
    Double(f64),
    Timestamp(DateTime<Utc>),
    TypedText(String, &'static str),
    Json(Value, &'static str),
}

impl BoundValue {
    fn cast(&self) -> &'static str {
        match self {
            Self::Text(_) => "::text",
            Self::Bool(_) => "::boolean",
            Self::BigInt(_) => "::bigint",
            Self::Numeric(_) => "::numeric",
            Self::Double(_) => "::double precision",
            Self::Timestamp(_) => "::timestamptz",
            Self::TypedText(_, cast) | Self::Json(_, cast) => cast,
        }
    }

    fn push_bound(self, qb: &mut QueryBuilder<Postgres>) {
        let cast = self.cast();
        match self {
            Self::Text(v) => {
                qb.push_bind(v);
            }
            Self::Bool(v) => {
                qb.push_bind(v);
            }
            Self::BigInt(v) => {
                qb.push_bind(v);
            }
            Self::Numeric(v) => {
                qb.push_bind(v);
            }
            Self::Double(v) => {
                qb.push_bind(v);
            }
            Self::Timestamp(v) => {
                qb.push_bind(v);
            }
            Self::TypedText(v, _) => {
                qb.push_bind(v);
            }
            Self::Json(v, _) => {
                qb.push_bind(v);
            }
        }
        qb.push(cast);
    }
}

#[derive(Debug)]
pub(super) enum Cell {
    Value(Option<BoundValue>),
    Now,
    False,
}

fn as_scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
        _ => None,
    }
}

fn numeric_text(value: &Value) -> Option<String> {
    match value {
        Value::Number(value) => Some(value.to_string()),
        Value::String(value) => {
            let value = value.trim();
            value
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite())?;
            Some(value.to_string())
        }
        _ => None,
    }
}

pub(super) fn convert_field(
    value: Option<&Value>,
    target_type: &str,
    graph_field_name: &str,
) -> Result<Option<BoundValue>, SyncError> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let invalid = || {
        SyncError::new(
            "invalid_field_value",
            format!("field '{graph_field_name}' cannot be converted to {target_type}"),
        )
    };
    let converted = match target_type {
        "TEXT" | "VARCHAR" | "CHAR" => BoundValue::Text(match value {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        }),
        "BOOLEAN" => BoundValue::Bool(match value {
            Value::Bool(b) => *b,
            Value::Number(n) if n.as_i64() == Some(0) => false,
            Value::Number(n) if n.as_i64() == Some(1) => true,
            Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" => true,
                "false" | "0" | "no" => false,
                _ => return Err(invalid()),
            },
            _ => return Err(invalid()),
        }),
        "SMALLINT" | "INTEGER" | "BIGINT" => {
            let parsed = match value {
                Value::Number(n) => n.as_i64().ok_or_else(invalid)?,
                Value::String(s) => s.trim().parse::<i64>().map_err(|_| invalid())?,
                _ => return Err(invalid()),
            };
            match target_type {
                "SMALLINT" if i16::try_from(parsed).is_err() => return Err(invalid()),
                "INTEGER" if i32::try_from(parsed).is_err() => return Err(invalid()),
                _ => {}
            }
            BoundValue::BigInt(parsed)
        }
        "NUMERIC" => {
            let text = match value {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.trim().to_string(),
                _ => return Err(invalid()),
            };
            let parsed = text.parse::<f64>().map_err(|_| invalid())?;
            if !parsed.is_finite() {
                return Err(invalid());
            }
            BoundValue::Numeric(text)
        }
        "REAL" | "DOUBLE PRECISION" => {
            let parsed = match value {
                Value::Number(n) => n.as_f64().ok_or_else(invalid)?,
                Value::String(s) => s.trim().parse::<f64>().map_err(|_| invalid())?,
                _ => return Err(invalid()),
            };
            if !parsed.is_finite() {
                return Err(invalid());
            }
            BoundValue::Double(parsed)
        }
        "MONEY" => {
            let text = numeric_text(value).ok_or_else(invalid)?;
            BoundValue::TypedText(text, "::money")
        }
        "OID" => {
            let text = numeric_text(value).ok_or_else(invalid)?;
            text.parse::<u32>().map_err(|_| invalid())?;
            BoundValue::TypedText(text, "::oid")
        }
        "DATE" => {
            let text = value.as_str().ok_or_else(invalid)?;
            let date_text = text.get(..10).ok_or_else(invalid)?;
            let date = NaiveDate::parse_from_str(date_text, "%Y-%m-%d").map_err(|_| invalid())?;
            BoundValue::TypedText(date.to_string(), "::date")
        }
        "TIME" => {
            let text = value.as_str().ok_or_else(invalid)?;
            let time = text
                .parse::<NaiveTime>()
                .or_else(|_| NaiveTime::parse_from_str(text, "%H:%M"))
                .map_err(|_| invalid())?;
            BoundValue::TypedText(time.to_string(), "::time")
        }
        "TIMETZ" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::timetz"),
        "TIMESTAMP" => {
            let text = value.as_str().ok_or_else(invalid)?;
            let normalized = if let Ok(parsed) = DateTime::parse_from_rfc3339(text) {
                parsed.to_rfc3339()
            } else {
                NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f")
                    .or_else(|_| NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S%.f"))
                    .map_err(|_| invalid())?
                    .to_string()
            };
            BoundValue::TypedText(normalized, "::timestamptz::timestamp")
        }
        "INTERVAL" => {
            BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::interval")
        }
        "TIMESTAMPTZ" => {
            let text = value.as_str().ok_or_else(invalid)?;
            let parsed = DateTime::parse_from_rfc3339(text).map_err(|_| invalid())?;
            BoundValue::Timestamp(parsed.with_timezone(&Utc))
        }
        "UUID" => {
            let text = value.as_str().ok_or_else(invalid)?;
            let uuid = Uuid::parse_str(text).map_err(|_| invalid())?;
            BoundValue::TypedText(uuid.to_string(), "::uuid")
        }
        "JSON" => BoundValue::Json(value.clone(), "::json"),
        "JSONB" => BoundValue::Json(value.clone(), "::jsonb"),
        "XML" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::xml"),
        "BYTEA" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::bytea"),
        "INET" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::inet"),
        "CIDR" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::cidr"),
        "MACADDR" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::macaddr"),
        "MACADDR8" => {
            BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::macaddr8")
        }
        "POINT" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::point"),
        "LINE" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::line"),
        "LSEG" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::lseg"),
        "BOX" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::box"),
        "PATH" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::path"),
        "POLYGON" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::polygon"),
        "CIRCLE" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::circle"),
        "INT4RANGE" => {
            BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::int4range")
        }
        "INT8RANGE" => {
            BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::int8range")
        }
        "NUMRANGE" => {
            BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::numrange")
        }
        "TSRANGE" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::tsrange"),
        "TSTZRANGE" => {
            BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::tstzrange")
        }
        "DATERANGE" => {
            BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::daterange")
        }
        "TSVECTOR" => {
            BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::tsvector")
        }
        "TSQUERY" => BoundValue::TypedText(as_scalar_text(value).ok_or_else(invalid)?, "::tsquery"),
        _ => {
            return Err(SyncError::internal(format!(
                "unsupported target type '{target_type}'"
            )));
        }
    };
    Ok(Some(converted))
}

pub(super) fn row_cells(
    mapping: &TargetMapping,
    item: &GraphListItem,
) -> Result<Vec<Cell>, SyncError> {
    let mut cells = Vec::with_capacity(mapping.columns.len() + 5);
    cells.push(Cell::Value(Some(BoundValue::Text(item.id.clone()))));
    let created = item
        .fields
        .get("Created")
        .or_else(|| item.fields.get("createdDateTime"));
    let modified = item
        .fields
        .get("Modified")
        .or_else(|| item.fields.get("lastModifiedDateTime"));
    cells.push(Cell::Value(convert_field(
        created,
        "TIMESTAMPTZ",
        "Created",
    )?));
    cells.push(Cell::Value(convert_field(
        modified,
        "TIMESTAMPTZ",
        "Modified",
    )?));
    cells.push(Cell::Now);
    cells.push(Cell::False);
    for column in &mapping.columns {
        let value = item.fields.get(&column.graph_field_name);
        cells.push(Cell::Value(convert_field(
            value,
            &column.target_type,
            &column.graph_field_name,
        )?));
    }
    Ok(cells)
}

pub(super) fn all_column_names(mapping: &TargetMapping) -> Result<Vec<String>, SyncError> {
    let mut names = vec![
        quote_ident("sharepoint_item_id")?,
        quote_ident("created_at")?,
        quote_ident("modified_at")?,
        quote_ident("synced_at")?,
        quote_ident("is_deleted")?,
    ];
    for column in &mapping.columns {
        names.push(quote_ident(&column.target_column_name)?);
    }
    Ok(names)
}

pub(super) fn quote_ident_or_err(name: &str) -> Result<String, SyncError> {
    quote_ident(name)
        .map_err(|_| SyncError::new("invalid_identifier", format!("invalid identifier '{name}'")))
}

pub(super) fn qualified_table_or_err(schema: &str, table: &str) -> Result<String, SyncError> {
    qualified_table(schema, table)
        .map_err(|_| SyncError::new("invalid_identifier", "invalid target table"))
}

pub(super) fn build_upsert(
    mapping: &TargetMapping,
    items: &[GraphListItem],
) -> Result<QueryBuilder<Postgres>, SyncError> {
    if items.is_empty() {
        return Ok(QueryBuilder::<Postgres>::new(""));
    }
    validate_schema_name(&mapping.schema)
        .map_err(|_| SyncError::new("invalid_identifier", "invalid target schema"))?;
    validate_table_name(&mapping.table)
        .map_err(|_| SyncError::new("invalid_identifier", "invalid target table"))?;
    for column in &mapping.columns {
        validate_column_name(&column.target_column_name)
            .map_err(|_| SyncError::new("invalid_identifier", "invalid target column"))?;
        validate_target_type(&column.target_type)
            .map_err(|_| SyncError::new("invalid_target_type", "invalid target column type"))?;
    }

    let names = all_column_names(mapping)?;
    let rows = items
        .iter()
        .map(|item| row_cells(mapping, item))
        .collect::<Result<Vec<_>, _>>()?;

    let mut qb = QueryBuilder::<Postgres>::new("INSERT INTO ");
    qb.push(qualified_table_or_err(&mapping.schema, &mapping.table)?);
    qb.push(" (");
    qb.push(names.join(", "));
    qb.push(") VALUES ");
    for (index, cells) in rows.iter().enumerate() {
        if index > 0 {
            qb.push(", ");
        }
        qb.push("(");
        for (cell_index, cell) in cells.iter().enumerate() {
            if cell_index > 0 {
                qb.push(", ");
            }
            match cell {
                Cell::Value(Some(value)) => value.clone().push_bound(&mut qb),
                Cell::Value(None) => {
                    qb.push("NULL");
                }
                Cell::Now => {
                    qb.push("now()");
                }
                Cell::False => {
                    qb.push("false");
                }
            }
        }
        qb.push(")");
    }
    qb.push(" ON CONFLICT (");
    qb.push(quote_ident_or_err("sharepoint_item_id")?);
    qb.push(") DO UPDATE SET ");
    let mut updates = qb.separated(", ");
    for (index, name) in names.iter().enumerate() {
        if index == 0 {
            continue;
        }
        match rows[0][index] {
            Cell::Now => {
                updates.push(format!("{name} = now()"));
            }
            Cell::False => {
                updates.push(format!("{name} = false"));
            }
            Cell::Value(_) => {
                updates.push(format!("{name} = EXCLUDED.{name}"));
            }
        }
    }
    Ok(qb)
}

pub(super) async fn load_target_mapping(
    pool: &PgPool,
    connection_id: Uuid,
) -> Result<TargetMapping, SyncError> {
    #[derive(sqlx::FromRow)]
    struct MappingRow {
        target_schema: String,
        target_table: String,
        version: i32,
        last_validated_at: Option<DateTime<Utc>>,
        metadata_column_count: i32,
    }

    let row = sqlx::query_as::<_, MappingRow>(
        r#"
        SELECT target_schema, target_table, version, last_validated_at, metadata_column_count
        FROM schema_mappings
        WHERE connection_id = $1
        "#,
    )
    .bind(connection_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| {
        SyncError::conflict("schema_not_applied", "target schema has not been applied")
    })?;

    if row.last_validated_at.is_none() {
        return Err(SyncError::conflict(
            "schema_not_validated",
            "SharePoint metadata has not been validated for this schema",
        ));
    }

    #[derive(sqlx::FromRow)]
    struct ColumnRow {
        graph_field_name: String,
        target_column_name: String,
        target_type: String,
        is_included: bool,
    }

    let columns = sqlx::query_as::<_, ColumnRow>(
        r#"
        SELECT graph_field_name, target_column_name, target_type, is_included
        FROM sharepoint_column_mappings
        WHERE connection_id = $1
        ORDER BY display_order, graph_field_name
        "#,
    )
    .bind(connection_id)
    .fetch_all(pool)
    .await?;

    if row.metadata_column_count <= 0 || columns.len() != row.metadata_column_count as usize {
        return Err(SyncError::conflict(
            "schema_metadata_mismatch",
            "target schema metadata does not match current column mappings",
        ));
    }

    Ok(TargetMapping {
        schema: row.target_schema,
        table: row.target_table,
        version: row.version,
        columns: columns
            .into_iter()
            .filter(|column| column.is_included)
            .map(|c| MappedColumn {
                graph_field_name: c.graph_field_name,
                target_column_name: c.target_column_name,
                target_type: c.target_type,
            })
            .collect(),
    })
}

pub(super) async fn ensure_schema_current(
    pool: &PgPool,
    connection_id: Uuid,
    context: &MetadataContext,
    mapping: &TargetMapping,
) -> Result<(), SyncError> {
    let mut conn = pool.acquire().await?;
    let plan = crate::schema::manager::build_plan(
        &mut conn,
        connection_id,
        context
            .list
            .display_name
            .as_deref()
            .or(context.list.name.as_deref())
            .unwrap_or(""),
        &context.columns,
        &crate::schema::manager::PlanRequest::default(),
    )
    .await
    .map_err(|err| SyncError::conflict("schema_plan_failed", err.message))?;
    if plan.target_schema != mapping.schema || plan.target_table != mapping.table {
        return Err(SyncError::conflict(
            "schema_drift",
            "target schema drift detected; re-apply schema before syncing",
        ));
    }
    if !plan.ddl.is_empty() {
        return Err(SyncError::conflict(
            "schema_not_applied",
            format!(
                "{} pending schema DDL statement(s); re-apply schema before syncing",
                plan.ddl.len()
            ),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub(super) struct RunFinish {
    pub(super) run_type: &'static str,
    pub(super) stage: &'static str,
    pub(super) delta_link: Option<String>,
    pub(super) delta_supported: Option<bool>,
    pub(super) reset_cursor: bool,
    pub(super) fallback_reason: Option<&'static str>,
}

impl RunFinish {
    pub(super) fn full() -> Self {
        Self {
            run_type: "full",
            stage: "full_sync",
            delta_link: None,
            delta_supported: None,
            reset_cursor: true,
            fallback_reason: None,
        }
    }
}

pub(super) async fn mark_run_abandoned(
    pool: &PgPool,
    run_id: Uuid,
    code: &'static str,
    message: &str,
) {
    let updated = sqlx::query(
        r#"
        UPDATE sync_runs
        SET status = 'failed',
            error_code = $2,
            finished_at = now(),
            heartbeat_at = now()
        WHERE id = $1 AND status = 'running'
        "#,
    )
    .bind(run_id)
    .bind(code)
    .execute(pool)
    .await
    .map(|result| result.rows_affected())
    .unwrap_or(0);
    if updated > 0 {
        let _ = sqlx::query(
            "INSERT INTO sync_run_errors (run_id, error_code, message, details) VALUES ($1, $2, $3, '{\"stage\":\"abandoned\"}'::jsonb)",
        )
        .bind(run_id)
        .bind(code)
        .bind(message)
        .execute(pool)
        .await;
    }
}

pub(super) async fn tombstone_missing(
    pool: &PgPool,
    mapping: &TargetMapping,
    expected_ids: &BTreeSet<String>,
) -> Result<usize, SyncError> {
    let mut tx = pool.begin().await?;
    let table = qualified_table_or_err(&mapping.schema, &mapping.table)?;
    let is_deleted = quote_ident_or_err("is_deleted")?;
    let synced_at = quote_ident_or_err("synced_at")?;
    let id_col = quote_ident_or_err("sharepoint_item_id")?;
    let sql = format!(
        "UPDATE {table} SET {is_deleted} = true, {synced_at} = now() \
         WHERE {is_deleted} = false AND NOT ({id_col} = ANY($1))"
    );
    let affected = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(expected_ids.iter().cloned().collect::<Vec<_>>())
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;
    Ok(affected as usize)
}

pub(super) async fn create_run(
    pool: &PgPool,
    connection_id: Uuid,
    schema_version: i32,
    run_type: &'static str,
    fallback_reason: Option<&'static str>,
    origin: RunOrigin,
) -> Result<Uuid, SyncError> {
    sqlx::query(
        r#"
        UPDATE sync_runs
        SET status = 'failed', error_code = 'abandoned', finished_at = now()
        WHERE connection_id = $1
          AND status = 'running'
          AND heartbeat_at < now() - interval '6 hours'
        "#,
    )
    .bind(connection_id)
    .execute(pool)
    .await?;
    match sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO sync_runs (connection_id, job_id, status, trigger, schema_version, run_type, fallback_reason)
        VALUES ($1, $2, 'running', $3, $4, $5, $6)
        RETURNING id
        "#,
    )
    .bind(connection_id)
    .bind(origin.job_id)
    .bind(origin.trigger)
    .bind(schema_version)
    .bind(run_type)
    .bind(fallback_reason)
    .fetch_one(pool)
    .await
    {
        Ok(id) => Ok(id),
        Err(sqlx::Error::Database(db_err)) if db_err.is_unique_violation() => {
            Err(SyncError::conflict(
                "sync_already_running",
                "a synchronization run is already in progress",
            ))
        }
        Err(err) => Err(err.into()),
    }
}

pub(super) async fn update_progress(
    conn: &mut sqlx::PgConnection,
    run_id: Uuid,
    stats: &FullSyncStats,
) -> Result<(), SyncError> {
    sqlx::query(
        r#"
        UPDATE sync_runs
        SET items_read = $2,
            items_written = $3,
            items_inserted = $4,
            items_updated = $5,
            items_deleted = $6,
            items_skipped = $7,
            pages_read = $8,
            batches_applied = $9,
            retry_count = $10,
            throttling_count = $11,
            heartbeat_at = now()
        WHERE id = $1
        "#,
    )
    .bind(run_id)
    .bind(stats.items_read as i32)
    .bind(stats.items_written() as i32)
    .bind(stats.items_inserted as i32)
    .bind(stats.items_updated as i32)
    .bind(stats.items_deleted as i32)
    .bind(stats.items_skipped as i32)
    .bind(stats.pages_read as i32)
    .bind(stats.batches_applied as i32)
    .bind(stats.retry_count as i32)
    .bind(stats.throttling_count as i32)
    .execute(conn)
    .await?;
    Ok(())
}

pub(super) async fn record_error(
    conn: &mut sqlx::PgConnection,
    run_id: Uuid,
    code: &str,
    message: &str,
    stage: &'static str,
    details: Value,
) -> Result<(), SyncError> {
    let mut payload = json!({"stage": stage});
    if let (Some(object), Some(extra)) = (payload.as_object_mut(), details.as_object()) {
        for (key, value) in extra {
            object.insert(key.clone(), value.clone());
        }
    }
    sqlx::query(
        "INSERT INTO sync_run_errors (run_id, error_code, message, details) VALUES ($1, $2, $3, $4)",
    )
    .bind(run_id)
    .bind(code)
    .bind(message)
    .bind(payload)
    .execute(conn)
    .await?;
    Ok(())
}

pub(super) async fn finish_run(
    pool: &PgPool,
    connection_id: Uuid,
    run_id: Uuid,
    origin: RunOrigin,
    stats: &FullSyncStats,
    error: Option<(&str, &str)>,
    finish: &RunFinish,
) -> Result<(), SyncError> {
    let mut tx = pool.begin().await?;
    let status = if error.is_some() { "failed" } else { "success" };
    if let Some((code, message)) = error {
        record_error(
            &mut tx,
            run_id,
            code,
            message,
            finish.stage,
            json!({"fallback_reason": finish.fallback_reason}),
        )
        .await?;
    }
    update_progress(&mut tx, run_id, stats).await?;
    sqlx::query(
        r#"
        UPDATE sync_runs
        SET status = $2,
            error_code = $3,
            finished_at = now()
        WHERE id = $1
        "#,
    )
    .bind(run_id)
    .bind(status)
    .bind(error.map(|(code, _)| code))
    .execute(&mut *tx)
    .await?;
    sync_repo::ensure_state(&mut tx, connection_id).await?;
    let previous_failures: i32 =
        sqlx::query_scalar("SELECT consecutive_failures FROM sync_states WHERE connection_id = $1")
            .bind(connection_id)
            .fetch_one(&mut *tx)
            .await?;
    if error.is_none() {
        let new_cursor = if finish.reset_cursor {
            None
        } else {
            finish.delta_link.clone()
        };
        sqlx::query(
            r#"
            UPDATE sync_states
            SET status = 'success',
                last_success_at = now(),
                consecutive_failures = 0,
                delta_link = CASE WHEN $2 THEN $3 ELSE delta_link END,
                last_cursor = CASE WHEN $2 THEN $3 ELSE last_cursor END,
                delta_supported = COALESCE($4, delta_supported)
            WHERE connection_id = $1
            "#,
        )
        .bind(connection_id)
        .bind(finish.reset_cursor || finish.delta_link.is_some())
        .bind(new_cursor)
        .bind(finish.delta_supported)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query(
            r#"
            UPDATE sync_states
            SET status = 'failed',
                consecutive_failures = consecutive_failures + 1,
                delta_supported = COALESCE($2, delta_supported)
            WHERE connection_id = $1
            "#,
        )
        .bind(connection_id)
        .bind(finish.delta_supported)
        .execute(&mut *tx)
        .await?;
    }
    if let Some((code, _)) = error {
        crate::notifications::enqueue_sync_event(
            &mut tx,
            connection_id,
            run_id,
            "sync.failed",
            "error",
            Some(code),
        )
        .await?;
    } else if previous_failures > 0 {
        crate::notifications::enqueue_sync_event(
            &mut tx,
            connection_id,
            run_id,
            "sync.recovered",
            "info",
            None,
        )
        .await?;
    }
    let audit_action = if error.is_some() {
        "sync.run_failed"
    } else {
        "sync.run_succeeded"
    };
    let audit_details = json!({
        "run_id": run_id,
        "trigger": origin.trigger,
        "run_type": finish.run_type,
        "status": status,
        "items_read": stats.items_read,
        "items_inserted": stats.items_inserted,
        "items_updated": stats.items_updated,
        "items_deleted": stats.items_deleted,
        "items_skipped": stats.items_skipped,
        "pages_read": stats.pages_read,
        "batches_applied": stats.batches_applied,
        "retry_count": stats.retry_count,
        "throttling_count": stats.throttling_count,
        "fallback_reason": finish.fallback_reason,
        "error_code": error.map(|(code, _)| code),
    });
    if origin.actor_user_id.is_some() {
        audit::append(
            &mut tx,
            origin.actor_user_id,
            audit_action,
            Some("sharepoint_connection"),
            Some(&connection_id.to_string()),
            Some(&audit_details),
        )
        .await?;
    } else {
        audit::append_system(
            &mut tx,
            audit_action,
            Some("sharepoint_connection"),
            Some(&connection_id.to_string()),
            Some(&audit_details),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(super) async fn apply_batch(
    pool: &PgPool,
    mapping: &TargetMapping,
    items: &[GraphListItem],
) -> Result<(usize, usize), SyncError> {
    let mut deduped: BTreeMap<String, GraphListItem> = BTreeMap::new();
    for item in items {
        if item.removed {
            continue;
        }
        deduped.insert(item.id.clone(), item.clone());
    }
    if deduped.is_empty() {
        return Ok((0, 0));
    }
    let active: Vec<GraphListItem> = deduped.into_values().collect();
    let mut tx = pool.begin().await?;
    let table = qualified_table_or_err(&mapping.schema, &mapping.table)?;
    let existing: BTreeSet<String> = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM {table} WHERE {} = ANY($1)",
        quote_ident_or_err("sharepoint_item_id")?,
        quote_ident_or_err("sharepoint_item_id")?,
    )))
    .bind(active.iter().map(|i| i.id.clone()).collect::<Vec<_>>())
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();
    let inserted = active.len() - existing.len();
    let updated = existing.len();
    build_upsert(mapping, &active)?
        .build()
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((inserted, updated))
}

pub(crate) async fn run_full_sync(
    pool: &PgPool,
    connection_id: Uuid,
    origin: RunOrigin,
    context: &MetadataContext,
    client: &dyn GraphConnector,
    options: FullSyncOptions,
) -> Result<FullSyncResult, SyncError> {
    let mapping = load_target_mapping(pool, connection_id).await?;
    ensure_schema_current(pool, connection_id, context, &mapping).await?;
    let finish = RunFinish::full();
    let run_id = create_run(
        pool,
        connection_id,
        mapping.version,
        finish.run_type,
        None,
        origin,
    )
    .await?;
    let mut conn = match pool.acquire().await {
        Ok(conn) => conn,
        Err(err) => {
            mark_run_abandoned(
                pool,
                run_id,
                "sync_start_failed",
                "failed to acquire database connection",
            )
            .await;
            return Err(err.into());
        }
    };
    let started_details = json!({
        "run_id": run_id,
        "trigger": origin.trigger,
        "run_type": finish.run_type,
        "schema_version": mapping.version,
    });
    let audit_result = if origin.actor_user_id.is_some() {
        audit::append(
            &mut conn,
            origin.actor_user_id,
            "sync.run_started",
            Some("sharepoint_connection"),
            Some(&connection_id.to_string()),
            Some(&started_details),
        )
        .await
    } else {
        audit::append_system(
            &mut conn,
            "sync.run_started",
            Some("sharepoint_connection"),
            Some(&connection_id.to_string()),
            Some(&started_details),
        )
        .await
    };
    if let Err(err) = audit_result {
        mark_run_abandoned(
            pool,
            run_id,
            "sync_start_failed",
            "failed to record sync start",
        )
        .await;
        return Err(err.into());
    }
    drop(conn);

    let (page_size, batch_size) = options.bounded();
    let mut stats = FullSyncStats::default();
    let mut expected_ids: BTreeSet<String> = BTreeSet::new();
    let mut next_link: Option<String> = None;
    let mut page_index = 0;

    loop {
        let page = match client
            .list_items_page(
                &context.site.id,
                &context.list.id,
                next_link.as_deref(),
                page_size,
            )
            .await
        {
            Ok(page) => page,
            Err(err) => {
                let (code, message, status, retry_after_seconds) =
                    crate::connections::graph_error_sync(&err);
                finish_run(
                    pool,
                    connection_id,
                    run_id,
                    origin,
                    &stats,
                    Some((code, &message)),
                    &finish,
                )
                .await?;
                return Err(SyncError {
                    code,
                    message,
                    status,
                    retry_after_seconds,
                });
            }
        };
        page_index += 1;
        stats.pages_read += 1;
        stats.items_read += page.items.len();
        stats.items_skipped += page.items.iter().filter(|i| i.removed).count();
        for item in &page.items {
            if !item.removed {
                expected_ids.insert(item.id.clone());
            }
        }

        for chunk in page.items.chunks(batch_size) {
            match apply_batch(pool, &mapping, chunk).await {
                Ok((inserted, updated)) => {
                    stats.items_inserted += inserted;
                    stats.items_updated += updated;
                    stats.batches_applied += 1;
                    let progress = async {
                        let mut conn = pool.acquire().await?;
                        update_progress(&mut conn, run_id, &stats).await
                    }
                    .await;
                    if let Err(err) = progress {
                        let _ = finish_run(
                            pool,
                            connection_id,
                            run_id,
                            origin,
                            &stats,
                            Some((err.code, &err.message)),
                            &finish,
                        )
                        .await;
                        mark_run_abandoned(pool, run_id, err.code, &err.message).await;
                        return Err(err);
                    }
                }
                Err(err) => {
                    finish_run(
                        pool,
                        connection_id,
                        run_id,
                        origin,
                        &stats,
                        Some((err.code, &err.message)),
                        &finish,
                    )
                    .await?;
                    return Err(err);
                }
            }
        }

        match page.next_link {
            Some(link) if page_index < MAX_PAGES => next_link = Some(link),
            Some(_) => {
                let message = format!("full sync exceeded page limit of {MAX_PAGES}");
                finish_run(
                    pool,
                    connection_id,
                    run_id,
                    origin,
                    &stats,
                    Some(("sync_page_limit_exceeded", &message)),
                    &finish,
                )
                .await?;
                return Err(SyncError::conflict("sync_page_limit_exceeded", message));
            }
            None => break,
        }
    }

    match tombstone_missing(pool, &mapping, &expected_ids).await {
        Ok(deleted) => {
            if deleted > 0 {
                stats.items_deleted += deleted;
                stats.batches_applied += 1;
            }
        }
        Err(err) => {
            let _ = finish_run(
                pool,
                connection_id,
                run_id,
                origin,
                &stats,
                Some((err.code, &err.message)),
                &finish,
            )
            .await;
            mark_run_abandoned(pool, run_id, err.code, &err.message).await;
            return Err(err);
        }
    }
    finish_run(pool, connection_id, run_id, origin, &stats, None, &finish).await?;
    Ok(FullSyncResult {
        run_id,
        status: "success",
        connection_id,
        stats,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mapping() -> TargetMapping {
        TargetMapping {
            schema: "public".to_string(),
            table: "items".to_string(),
            version: 1,
            columns: vec![
                MappedColumn {
                    graph_field_name: "Title".to_string(),
                    target_column_name: "title".to_string(),
                    target_type: "TEXT".to_string(),
                },
                MappedColumn {
                    graph_field_name: "Count".to_string(),
                    target_column_name: "count".to_string(),
                    target_type: "BIGINT".to_string(),
                },
                MappedColumn {
                    graph_field_name: "Active".to_string(),
                    target_column_name: "active".to_string(),
                    target_type: "BOOLEAN".to_string(),
                },
                MappedColumn {
                    graph_field_name: "Score".to_string(),
                    target_column_name: "score".to_string(),
                    target_type: "NUMERIC".to_string(),
                },
                MappedColumn {
                    graph_field_name: "Extra".to_string(),
                    target_column_name: "extra".to_string(),
                    target_type: "JSONB".to_string(),
                },
            ],
        }
    }

    fn item() -> GraphListItem {
        GraphListItem {
            id: "1".to_string(),
            fields: json!({
                "Created": "2026-01-01T00:00:00Z",
                "Modified": "2026-01-02T00:00:00Z",
                "Title": "Hello",
                "Count": "42",
                "Active": true,
                "Score": 3.25,
                "Extra": {"nested": [1, 2]},
                "Ignored": "not mapped"
            }),
            etag: None,
            removed: false,
        }
    }

    #[test]
    fn bounded_options_clamp_to_safe_limits() {
        let (page, batch) = FullSyncOptions {
            page_size: Some(9999),
            batch_size: Some(0),
        }
        .bounded();
        assert_eq!(page, MAX_PAGE_SIZE);
        assert_eq!(batch, 1);
        assert_eq!(
            FullSyncOptions::default().bounded(),
            (DEFAULT_PAGE_SIZE, DEFAULT_BATCH_SIZE)
        );
    }

    #[test]
    fn convert_field_rejects_incompatible_values() {
        assert!(convert_field(Some(&json!("not a number")), "BIGINT", "Count").is_err());
        assert!(convert_field(Some(&json!({"a": 1})), "TIMESTAMPTZ", "Created").is_err());
        assert!(convert_field(Some(&json!("maybe")), "BOOLEAN", "Active").is_err());
        assert!(convert_field(Some(&json!("éééééééééé")), "DATE", "Date").is_err());
        assert!(convert_field(None, "TEXT", "Title").unwrap().is_none());
    }

    #[test]
    fn timestamp_without_timezone_converts_using_session_timezone() {
        let converted = convert_field(Some(&json!("2026-01-01T10:00:00Z")), "TIMESTAMP", "Tanggal")
            .expect("convert")
            .expect("value");
        match converted {
            BoundValue::TypedText(value, cast) => {
                assert_eq!(value, "2026-01-01T10:00:00+00:00");
                assert_eq!(cast, "::timestamptz::timestamp");
            }
            other => panic!("unexpected bound value: {other:?}"),
        }
    }

    #[test]
    fn build_upsert_sql_quotes_identifiers_and_updates_system_columns() {
        let sql = build_upsert(&mapping(), &[item()]).unwrap().into_sql();
        let sql = sql.as_str();
        assert!(sql.contains("INSERT INTO \"public\".\"items\""));
        assert!(sql.contains("\"sharepoint_item_id\""));
        assert!(sql.contains("ON CONFLICT (\"sharepoint_item_id\") DO UPDATE SET"));
        assert!(sql.contains("\"synced_at\" = now()"));
        assert!(sql.contains("\"is_deleted\" = false"));
        assert!(sql.contains("\"title\" = EXCLUDED.\"title\""));
        assert!(!sql.contains("Ignored"));
    }

    #[test]
    fn build_upsert_sql_rejects_unsafe_identifier() {
        let mut bad = mapping();
        bad.columns[0].target_column_name = "title\"; DROP TABLE items; --".to_string();
        assert!(build_upsert(&bad, &[item()]).is_err());
    }
}
