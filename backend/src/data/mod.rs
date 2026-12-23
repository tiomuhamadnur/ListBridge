use std::collections::BTreeMap;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::get};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

use crate::auth::{AppState, AuthUser, require_permission};
use crate::repositories::connections as repo;
use crate::schema::identifier::{is_system_column, qualified_table, quote_ident};

const MAX_FILTERS: usize = 20;
const MAX_SEARCH_CHARS: usize = 200;
const MAX_PAGE_SIZE: u32 = 200;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/connections/{id}/data", get(list_connection_data))
}

#[derive(Debug, Default, Deserialize)]
pub struct DataQuery {
    pub search: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub sort: Option<String>,
    pub direction: Option<String>,
    pub filters: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct DataFilter {
    pub column: String,
    pub op: String,
    #[serde(default)]
    pub value: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DataColumn {
    pub name: String,
    pub data_type: String,
    pub filter_kind: &'static str,
    pub is_system: bool,
}

#[derive(Debug, Serialize)]
struct DataPage {
    connection_id: Uuid,
    target_schema: String,
    target_table: String,
    columns: Vec<DataColumn>,
    rows: Value,
    total: i64,
    limit: i64,
    offset: i64,
    sort: String,
    direction: String,
}

fn error(status: StatusCode, code: &'static str, message: impl Into<String>) -> Response {
    (
        status,
        Json(json!({"error": code, "message": message.into()})),
    )
        .into_response()
}

fn filter_kind(data_type: &str) -> &'static str {
    match data_type {
        "boolean" => "boolean",
        "smallint" | "integer" | "bigint" | "numeric" | "real" | "double precision" | "money"
        | "oid" => "number",
        "date"
        | "time without time zone"
        | "time with time zone"
        | "timestamp with time zone"
        | "timestamp without time zone" => "date",
        _ => "text",
    }
}

fn cast_for(data_type: &str) -> Option<&'static str> {
    match data_type {
        "smallint" | "integer" | "bigint" | "numeric" | "real" | "double precision" | "money"
        | "oid" => Some("numeric"),
        "boolean" => Some("boolean"),
        "date" => Some("date"),
        "time without time zone" => Some("time"),
        "time with time zone" => Some("timetz"),
        "timestamp without time zone" => Some("timestamp"),
        "timestamp with time zone" => Some("timestamptz"),
        _ => None,
    }
}

fn push_filter(
    column: &DataColumn,
    filter: &DataFilter,
    binds: &mut Vec<String>,
) -> Result<String, Response> {
    let quoted = quote_ident(&column.name).map_err(|_| {
        error(
            StatusCode::BAD_REQUEST,
            "invalid_filter_column",
            "unsafe column",
        )
    })?;
    let op = filter.op.as_str();
    if matches!(op, "is_null" | "not_null") {
        return Ok(format!(
            "{quoted} IS {}NULL",
            if op == "not_null" { "NOT " } else { "" }
        ));
    }
    let value = match filter.value.as_ref() {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Number(value)) => value.to_string(),
        Some(Value::Bool(value)) => value.to_string(),
        _ => {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "invalid_filter_value",
                format!("filter '{}' requires a scalar value", filter.column),
            ));
        }
    };
    let sql_op = match op {
        "eq" => "=",
        "neq" => "<>",
        "gt" => ">",
        "gte" => ">=",
        "lt" => "<",
        "lte" => "<=",
        "contains" | "starts_with" | "ends_with" => {
            binds.push(value);
            let index = binds.len();
            let pattern = match op {
                "contains" => format!("'%' || ${index} || '%'"),
                "starts_with" => format!("${index} || '%'"),
                _ => format!("'%' || ${index}"),
            };
            return Ok(format!("{quoted}::text ILIKE {pattern}"));
        }
        _ => {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "invalid_filter_operator",
                format!("unsupported operator '{op}'"),
            ));
        }
    };
    binds.push(value);
    let index = binds.len();
    match cast_for(&column.data_type) {
        Some(cast) => Ok(format!("{quoted} {sql_op} ${index}::{cast}")),
        None => Ok(format!("{quoted}::text {sql_op} ${index}")),
    }
}

fn build_where(
    search: Option<&str>,
    filters: &[DataFilter],
    columns: &[DataColumn],
    binds: &mut Vec<String>,
) -> Result<String, Response> {
    let mut parts = Vec::new();
    if let Some(search) = search.map(str::trim).filter(|value| !value.is_empty()) {
        if search.chars().count() > MAX_SEARCH_CHARS {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "invalid_search",
                format!("search must be at most {MAX_SEARCH_CHARS} characters"),
            ));
        }
        binds.push(search.to_string());
        let index = binds.len();
        let mut clauses = Vec::with_capacity(columns.len());
        for column in columns {
            let quoted = quote_ident(&column.name).map_err(|_| {
                error(
                    StatusCode::BAD_REQUEST,
                    "invalid_column",
                    "unsafe target column",
                )
            })?;
            clauses.push(format!("{quoted}::text ILIKE '%' || ${index} || '%'"));
        }
        if !clauses.is_empty() {
            parts.push(format!("({})", clauses.join(" OR ")));
        }
    }
    let by_name: BTreeMap<&str, &DataColumn> = columns
        .iter()
        .map(|column| (column.name.as_str(), column))
        .collect();
    for filter in filters {
        let Some(column) = by_name.get(filter.column.as_str()) else {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "invalid_filter_column",
                format!("unknown column '{}'", filter.column),
            ));
        };
        parts.push(push_filter(column, filter, binds)?);
    }
    if parts.is_empty() {
        Ok(String::new())
    } else {
        Ok(format!(" WHERE {}", parts.join(" AND ")))
    }
}

fn resolve_sort(
    requested: Option<&str>,
    requested_direction: Option<&str>,
    columns: &[DataColumn],
) -> Result<(String, String), Response> {
    let direction = match requested_direction.map(str::trim) {
        None | Some("") | Some("desc") => "desc".to_string(),
        Some("asc") => "asc".to_string(),
        Some(_) => {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "invalid_sort_direction",
                "direction must be asc or desc",
            ));
        }
    };
    let sort = match requested {
        Some(value) if !value.trim().is_empty() => {
            let value = value.trim();
            if !columns.iter().any(|column| column.name == value) {
                return Err(error(
                    StatusCode::BAD_REQUEST,
                    "invalid_sort_column",
                    format!("unknown sort column '{value}'"),
                ));
            }
            value.to_string()
        }
        _ => columns
            .iter()
            .find(|column| column.name == "synced_at")
            .or_else(|| columns.first())
            .map(|column| column.name.clone())
            .unwrap_or_default(),
    };
    Ok((sort, direction))
}

async fn list_connection_data(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Query(query): Query<DataQuery>,
) -> Response {
    if let Err(response) = require_permission(&user, "connections.read") {
        return response;
    }
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "data_query_failed",
                "database unavailable",
            );
        }
    };
    if let Err(response) = ensure_connection(&mut conn, id).await {
        return response;
    }
    let mapping: Option<(String, String)> = match sqlx::query_as(
        "SELECT target_schema, target_table FROM schema_mappings WHERE connection_id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    {
        Ok(mapping) => mapping,
        Err(_) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "data_query_failed",
                "failed to load schema mapping",
            );
        }
    };
    let Some((target_schema, target_table)) = mapping else {
        return error(
            StatusCode::CONFLICT,
            "schema_not_configured",
            "apply column mapping before viewing data",
        );
    };
    let target = match qualified_table(&target_schema, &target_table) {
        Ok(target) => target,
        Err(_) => {
            return error(
                StatusCode::CONFLICT,
                "invalid_target_table",
                "stored target table is not safe to query",
            );
        }
    };
    let columns = match load_columns(&mut conn, id, &target_schema, &target_table).await {
        Ok(columns) => columns,
        Err(_) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "data_query_failed",
                "failed to inspect target table",
            );
        }
    };
    if columns.is_empty() {
        return error(
            StatusCode::CONFLICT,
            "target_table_missing",
            "mapped target table does not exist",
        );
    }

    let filters = match parse_filters(query.filters.as_deref()) {
        Ok(filters) => filters,
        Err(response) => return response,
    };
    let mut binds = Vec::new();
    let where_clause = match build_where(query.search.as_deref(), &filters, &columns, &mut binds) {
        Ok(clause) => clause,
        Err(response) => return response,
    };
    let (sort, direction) =
        match resolve_sort(query.sort.as_deref(), query.direction.as_deref(), &columns) {
            Ok(sort) => sort,
            Err(response) => return response,
        };
    let sort_ident = match quote_ident(&sort) {
        Ok(sort) => sort,
        Err(_) => {
            return error(
                StatusCode::BAD_REQUEST,
                "invalid_sort_column",
                "unsafe sort column",
            );
        }
    };
    let limit = i64::from(query.limit.unwrap_or(50).clamp(1, MAX_PAGE_SIZE));
    let offset = i64::from(query.offset.unwrap_or(0));
    let direction_sql = if direction == "asc" { "ASC" } else { "DESC" };

    let count_sql = format!("SELECT count(*) FROM {target}{where_clause}");
    let mut count_query = sqlx::query_scalar::<_, i64>(AssertSqlSafe(count_sql));
    for value in &binds {
        count_query = count_query.bind(value.as_str());
    }
    let total = match count_query.fetch_one(&mut *conn).await {
        Ok(total) => total,
        Err(_) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "data_query_failed",
                "failed to count rows",
            );
        }
    };

    let limit_index = binds.len() + 1;
    let offset_index = binds.len() + 2;
    let selected_columns = columns
        .iter()
        .map(|column| quote_ident(&column.name))
        .collect::<Result<Vec<_>, _>>();
    let selected_columns = match selected_columns {
        Ok(columns) if !columns.is_empty() => columns.join(", "),
        _ => {
            return error(
                StatusCode::CONFLICT,
                "target_table_missing",
                "mapped target table has no readable columns",
            );
        }
    };
    let rows_sql = format!(
        "SELECT COALESCE(json_agg(row_to_json(page)), '[]'::json) FROM (SELECT {selected_columns} FROM {target}{where_clause} ORDER BY {sort_ident} {direction_sql} LIMIT ${limit_index} OFFSET ${offset_index}) page"
    );
    let mut rows_query = sqlx::query_scalar::<_, sqlx::types::Json<Value>>(AssertSqlSafe(rows_sql));
    for value in &binds {
        rows_query = rows_query.bind(value.as_str());
    }
    let rows = match rows_query
        .bind(limit)
        .bind(offset)
        .fetch_one(&mut *conn)
        .await
    {
        Ok(sqlx::types::Json(rows)) => rows,
        Err(_) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "data_query_failed",
                "failed to load rows",
            );
        }
    };

    Json(DataPage {
        connection_id: id,
        target_schema,
        target_table,
        columns,
        rows,
        total,
        limit,
        offset,
        sort,
        direction,
    })
    .into_response()
}

async fn ensure_connection(conn: &mut PgConnection, id: Uuid) -> Result<(), Response> {
    match repo::get(conn, id).await {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(error(
            StatusCode::NOT_FOUND,
            "not_found",
            "connection not found",
        )),
        Err(_) => Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "data_query_failed",
            "failed to load connection",
        )),
    }
}

async fn load_columns(
    conn: &mut PgConnection,
    connection_id: Uuid,
    schema: &str,
    table: &str,
) -> Result<Vec<DataColumn>, sqlx::Error> {
    #[derive(sqlx::FromRow)]
    struct ColumnRow {
        column_name: String,
        data_type: String,
        is_included: Option<bool>,
        display_order: Option<i32>,
        ordinal_position: i32,
    }

    let mut rows: Vec<ColumnRow> = sqlx::query_as(
        r#"
        SELECT c.column_name, c.data_type, m.is_included, m.display_order, c.ordinal_position
        FROM information_schema.columns c
        LEFT JOIN sharepoint_column_mappings m
            ON m.connection_id = $3 AND m.target_column_name = c.column_name
        WHERE c.table_schema = $1 AND c.table_name = $2
        ORDER BY c.ordinal_position
        "#,
    )
    .bind(schema)
    .bind(table)
    .bind(connection_id)
    .fetch_all(&mut *conn)
    .await?;
    rows.retain(|row| is_system_column(&row.column_name) || row.is_included == Some(true));
    rows.sort_by_key(|row| {
        if is_system_column(&row.column_name) {
            (0, row.ordinal_position)
        } else {
            (1, row.display_order.unwrap_or(i32::MAX))
        }
    });
    Ok(rows
        .into_iter()
        .map(|row| DataColumn {
            filter_kind: filter_kind(&row.data_type),
            is_system: is_system_column(&row.column_name),
            name: row.column_name,
            data_type: row.data_type,
        })
        .collect())
}

fn parse_filters(raw: Option<&str>) -> Result<Vec<DataFilter>, Response> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(Vec::new());
    };
    let filters: Vec<DataFilter> = serde_json::from_str(raw).map_err(|_| {
        error(
            StatusCode::BAD_REQUEST,
            "invalid_filters",
            "filters must be a JSON array",
        )
    })?;
    if filters.len() > MAX_FILTERS {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "too_many_filters",
            format!("at most {MAX_FILTERS} filters are allowed"),
        ));
    }
    Ok(filters)
}

#[cfg(test)]
mod tests {
    use super::{DataColumn, DataFilter, build_where, filter_kind, resolve_sort};
    use serde_json::json;

    fn column(name: &str, data_type: &str) -> DataColumn {
        DataColumn {
            name: name.to_string(),
            data_type: data_type.to_string(),
            filter_kind: filter_kind(data_type),
            is_system: false,
        }
    }

    #[test]
    fn maps_filter_kinds_from_postgres_types() {
        assert_eq!(filter_kind("text"), "text");
        assert_eq!(filter_kind("bigint"), "number");
        assert_eq!(filter_kind("timestamp with time zone"), "date");
        assert_eq!(filter_kind("boolean"), "boolean");
    }

    #[test]
    fn builds_parameterized_search_and_filters() {
        let columns = vec![column("title", "text"), column("count", "bigint")];
        let filters = vec![
            DataFilter {
                column: "title".to_string(),
                op: "contains".to_string(),
                value: Some(json!("alpha")),
            },
            DataFilter {
                column: "count".to_string(),
                op: "gte".to_string(),
                value: Some(json!(2)),
            },
        ];
        let mut binds = Vec::new();
        let clause = build_where(Some("needle"), &filters, &columns, &mut binds).expect("clause");
        assert!(clause.contains("\"title\"::text ILIKE '%' || $1 || '%'"));
        assert!(clause.contains("\"title\"::text ILIKE '%' || $2 || '%'"));
        assert!(clause.contains("\"count\" >= $3::numeric"));
        assert_eq!(binds, vec!["needle", "alpha", "2"]);
    }

    #[test]
    fn rejects_unknown_filter_column_and_sort() {
        let columns = vec![column("title", "text")];
        let filters = vec![DataFilter {
            column: "missing".to_string(),
            op: "eq".to_string(),
            value: Some(json!("x")),
        }];
        let mut binds = Vec::new();
        assert!(build_where(None, &filters, &columns, &mut binds).is_err());
        assert!(resolve_sort(Some("missing"), None, &columns).is_err());
    }

    #[test]
    fn defaults_sort_to_synced_at_when_available() {
        let columns = vec![
            column("title", "text"),
            column("synced_at", "timestamp with time zone"),
        ];
        let (sort, direction) = resolve_sort(None, Some("asc"), &columns).expect("sort");
        assert_eq!(sort, "synced_at");
        assert_eq!(direction, "asc");
    }
}
