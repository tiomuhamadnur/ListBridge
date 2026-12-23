use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use crate::graph::GraphColumn;
use crate::repositories::audit;

use super::SchemaError;
use super::identifier::{
    SYSTEM_COLUMNS, normalize_column_name, propose_table_name, qualified_table, quote_ident,
    validate_column_name, validate_schema_name, validate_table_name,
};
use super::types::{ensure_safe_transition, map_graph_type, validate_target_type};

pub const SOURCE_IDENTITY_FIELD: &str = "sharepoint_item_id";

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PlanRequest {
    pub target_table: Option<String>,
    #[serde(default)]
    pub overrides: Vec<ColumnOverride>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ColumnOverride {
    pub graph_field_name: String,
    pub target_column_name: Option<String>,
    pub target_type: Option<String>,
    pub is_sensitive: Option<bool>,
    pub is_included: Option<bool>,
    pub display_order: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ColumnPlan {
    pub graph_field_name: String,
    pub display_name: Option<String>,
    pub graph_type: String,
    pub target_column_name: String,
    pub target_type: String,
    pub action: String,
    pub previous_column_name: Option<String>,
    pub previous_type: Option<String>,
    pub is_sensitive: bool,
    pub is_included: bool,
    pub display_order: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DdlStep {
    pub operation: String,
    pub object_name: String,
    pub from_type: Option<String>,
    pub to_type: Option<String>,
    pub sql: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SchemaPlan {
    pub connection_id: Uuid,
    pub target_schema: String,
    pub target_table: String,
    pub source_identity_field: String,
    pub version: i32,
    pub create_table: bool,
    pub metadata_complete: bool,
    pub metadata_column_count: usize,
    pub columns: Vec<ColumnPlan>,
    pub ddl: Vec<DdlStep>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, FromRow)]
struct MappingRow {
    graph_field_name: String,
    target_column_name: String,
    graph_type: String,
    target_type: String,
    is_sensitive: bool,
    is_included: bool,
    display_order: i32,
}

#[derive(Debug, Clone, FromRow)]
struct SchemaMappingRow {
    target_schema: String,
    target_table: String,
    source_identity_field: String,
    version: i32,
    last_validated_at: Option<DateTime<Utc>>,
    metadata_column_count: i32,
}

#[derive(Debug, Clone, FromRow)]
struct DbColumnRow {
    column_name: String,
    data_type: String,
}

#[derive(Debug, Clone)]
struct DesiredColumn {
    graph_field_name: String,
    display_name: Option<String>,
    graph_type: String,
    target_column_name: String,
    target_type: String,
    is_sensitive: bool,
    is_included: bool,
    display_order: i32,
}

fn normalize_db_type(data_type: &str) -> String {
    match data_type.to_ascii_lowercase().as_str() {
        "text" => "TEXT",
        "character varying" => "VARCHAR",
        "character" => "CHAR",
        "smallint" => "SMALLINT",
        "integer" => "INTEGER",
        "boolean" => "BOOLEAN",
        "bigint" => "BIGINT",
        "numeric" => "NUMERIC",
        "real" => "REAL",
        "double precision" => "DOUBLE PRECISION",
        "money" => "MONEY",
        "oid" => "OID",
        "date" => "DATE",
        "time without time zone" => "TIME",
        "time with time zone" => "TIMETZ",
        "timestamp without time zone" => "TIMESTAMP",
        "timestamp with time zone" => "TIMESTAMPTZ",
        "interval" => "INTERVAL",
        "uuid" => "UUID",
        "json" => "JSON",
        "jsonb" => "JSONB",
        "xml" => "XML",
        "bytea" => "BYTEA",
        "inet" => "INET",
        "cidr" => "CIDR",
        "macaddr" => "MACADDR",
        "macaddr8" => "MACADDR8",
        "point" => "POINT",
        "line" => "LINE",
        "lseg" => "LSEG",
        "box" => "BOX",
        "path" => "PATH",
        "polygon" => "POLYGON",
        "circle" => "CIRCLE",
        "int4range" => "INT4RANGE",
        "int8range" => "INT8RANGE",
        "numrange" => "NUMRANGE",
        "tsrange" => "TSRANGE",
        "tstzrange" => "TSTZRANGE",
        "daterange" => "DATERANGE",
        "tsvector" => "TSVECTOR",
        "tsquery" => "TSQUERY",
        other => other,
    }
    .to_string()
}

fn expected_system_types() -> BTreeMap<&'static str, &'static str> {
    BTreeMap::from([
        ("sharepoint_item_id", "TEXT"),
        ("created_at", "TIMESTAMPTZ"),
        ("modified_at", "TIMESTAMPTZ"),
        ("synced_at", "TIMESTAMPTZ"),
        ("is_deleted", "BOOLEAN"),
    ])
}

fn build_create_table_ddl(schema: &str, table: &str) -> Result<String, SchemaError> {
    let table = qualified_table(schema, table)?;
    Ok(format!(
        "CREATE TABLE {table} ({id} TEXT PRIMARY KEY, {created} TIMESTAMPTZ, {modified} TIMESTAMPTZ, {synced} TIMESTAMPTZ NOT NULL DEFAULT now(), {deleted} BOOLEAN NOT NULL DEFAULT false)",
        id = quote_ident(SOURCE_IDENTITY_FIELD)?,
        created = quote_ident("created_at")?,
        modified = quote_ident("modified_at")?,
        synced = quote_ident("synced_at")?,
        deleted = quote_ident("is_deleted")?,
    ))
}

fn build_add_column_ddl(
    schema: &str,
    table: &str,
    name: &str,
    ty: &str,
) -> Result<String, SchemaError> {
    Ok(format!(
        "ALTER TABLE {} ADD COLUMN {} {}",
        qualified_table(schema, table)?,
        quote_ident(name)?,
        validate_target_type(ty)?
    ))
}

fn build_rename_column_ddl(
    schema: &str,
    table: &str,
    from: &str,
    to: &str,
) -> Result<String, SchemaError> {
    Ok(format!(
        "ALTER TABLE {} RENAME COLUMN {} TO {}",
        qualified_table(schema, table)?,
        quote_ident(from)?,
        quote_ident(to)?
    ))
}

fn build_alter_type_ddl(
    schema: &str,
    table: &str,
    name: &str,
    to: &str,
) -> Result<String, SchemaError> {
    let ty = validate_target_type(to)?;
    Ok(format!(
        "ALTER TABLE {} ALTER COLUMN {} TYPE {ty} USING {}::{ty}",
        qualified_table(schema, table)?,
        quote_ident(name)?,
        quote_ident(name)?
    ))
}

fn build_drop_column_ddl(schema: &str, table: &str, name: &str) -> Result<String, SchemaError> {
    Ok(format!(
        "ALTER TABLE {} DROP COLUMN {}",
        qualified_table(schema, table)?,
        quote_ident(name)?
    ))
}

fn resolve_desired_columns(
    columns: &[GraphColumn],
    request: &PlanRequest,
    existing: &BTreeMap<String, MappingRow>,
) -> Result<Vec<DesiredColumn>, SchemaError> {
    if columns.is_empty() {
        return Err(SchemaError::new(
            "incomplete_metadata",
            "SharePoint column metadata is empty; refusing to plan schema changes",
        ));
    }
    let mut seen_fields = BTreeSet::new();
    for column in columns {
        if column.name.trim().is_empty() || !seen_fields.insert(column.name.clone()) {
            return Err(SchemaError::new(
                "incomplete_metadata",
                format!("invalid or duplicate Graph field '{}'", column.name),
            ));
        }
    }

    let mut overrides = BTreeMap::new();
    for item in &request.overrides {
        if overrides
            .insert(item.graph_field_name.clone(), item)
            .is_some()
        {
            return Err(SchemaError::new(
                "duplicate_override",
                format!("duplicate override for field '{}'", item.graph_field_name),
            ));
        }
    }

    let mut used = BTreeSet::new();
    let mut defaults = Vec::with_capacity(columns.len());
    for column in columns {
        let name = normalize_column_name(&column.name, &mut used)?;
        defaults.push(name);
    }

    let mut desired = Vec::with_capacity(columns.len());
    let mut final_names = BTreeSet::new();
    for (position, (column, default_name)) in columns.iter().zip(defaults).enumerate() {
        let override_item = overrides.get(&column.name);
        let previous = existing.get(&column.name);
        let is_included = override_item
            .and_then(|item| item.is_included)
            .or_else(|| previous.map(|item| item.is_included))
            .unwrap_or(true);
        let target_column_name = if !is_included {
            match previous {
                Some(prev) => validate_column_name(&prev.target_column_name)?,
                None => match override_item.and_then(|item| item.target_column_name.as_deref()) {
                    Some(raw) => validate_column_name(raw)?,
                    None => default_name,
                },
            }
        } else {
            match override_item.and_then(|item| item.target_column_name.as_deref()) {
                Some(raw) => validate_column_name(raw)?,
                None => match previous {
                    Some(prev) => validate_column_name(&prev.target_column_name)?,
                    None => default_name,
                },
            }
        };
        let base_type = previous
            .map(|prev| prev.target_type.clone())
            .unwrap_or_else(|| map_graph_type(&column.column_type).target_type);
        let target_type = if !is_included && previous.is_some() {
            base_type
        } else {
            match override_item.and_then(|item| item.target_type.as_deref()) {
                Some(raw) => {
                    let requested = validate_target_type(raw)?;
                    ensure_safe_transition(&column.name, &base_type, &requested, "override")?;
                    requested
                }
                None => base_type,
            }
        };
        if !final_names.insert(target_column_name.clone()) {
            return Err(SchemaError::new(
                "column_name_collision",
                format!("target column '{target_column_name}' collides with another mapping"),
            ));
        }
        let display_order = override_item
            .and_then(|item| item.display_order)
            .or_else(|| previous.map(|item| item.display_order))
            .unwrap_or(position as i32);
        if display_order < 0 {
            return Err(SchemaError::new(
                "invalid_display_order",
                "column display order must be zero or greater",
            ));
        }
        desired.push(DesiredColumn {
            graph_field_name: column.name.clone(),
            display_name: column.display_name.clone(),
            graph_type: column.column_type.clone(),
            target_column_name,
            target_type,
            is_sensitive: override_item
                .and_then(|o| o.is_sensitive)
                .or_else(|| previous.map(|prev| prev.is_sensitive))
                .unwrap_or(false),
            is_included,
            display_order,
        });
    }
    Ok(desired)
}

pub async fn build_plan(
    conn: &mut PgConnection,
    connection_id: Uuid,
    list_name: &str,
    columns: &[GraphColumn],
    request: &PlanRequest,
) -> Result<SchemaPlan, SchemaError> {
    let target_schema = validate_schema_name("public")?;
    let metadata_complete = !columns.is_empty();

    let mapping_row: Option<SchemaMappingRow> = sqlx::query_as::<_, SchemaMappingRow>(
        r#"
        SELECT target_schema, target_table, source_identity_field, version, last_validated_at, metadata_column_count
        FROM schema_mappings
        WHERE connection_id = $1
        "#,
    )
    .bind(connection_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|_| SchemaError::internal("failed to load schema mapping"))?;

    let target_table = match request.target_table.as_deref() {
        Some(raw) => validate_table_name(raw)?,
        None => match &mapping_row {
            Some(mapping) => validate_table_name(&mapping.target_table)?,
            None => propose_table_name(list_name)?,
        },
    };

    let mapping_rows: Vec<MappingRow> = sqlx::query_as::<_, MappingRow>(
        r#"
        SELECT graph_field_name, target_column_name, graph_type, target_type, is_sensitive, is_included, display_order
        FROM sharepoint_column_mappings
        WHERE connection_id = $1
        "#,
    )
    .bind(connection_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| SchemaError::internal("failed to load column mappings"))?;

    let existing: BTreeMap<String, MappingRow> = mapping_rows
        .into_iter()
        .map(|row| (row.graph_field_name.clone(), row))
        .collect();
    let desired = resolve_desired_columns(columns, request, &existing)?;

    let db_rows: Vec<DbColumnRow> = sqlx::query_as::<_, DbColumnRow>(
        r#"
        SELECT column_name, data_type
        FROM information_schema.columns
        WHERE table_schema = $1 AND table_name = $2
        "#,
    )
    .bind(&target_schema)
    .bind(&target_table)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| SchemaError::internal("failed to inspect target table"))?;
    let db_columns: BTreeMap<String, String> = db_rows
        .into_iter()
        .map(|row| (row.column_name, normalize_db_type(&row.data_type)))
        .collect();
    let table_exists = !db_columns.is_empty();

    if let Some(mapping) = &mapping_row {
        if !table_exists {
            return Err(SchemaError::conflict(
                "schema_drift",
                "mapped target table does not exist in PostgreSQL",
            ));
        }
        if mapping.target_schema != target_schema || mapping.target_table != target_table {
            return Err(SchemaError::conflict(
                "schema_drift",
                "target table cannot be renamed without an explicit migration; apply the same table name",
            ));
        }
        if mapping.source_identity_field != SOURCE_IDENTITY_FIELD {
            return Err(SchemaError::conflict(
                "schema_drift",
                "unsupported source identity field in existing mapping",
            ));
        }
        if mapping.last_validated_at.is_none() || mapping.metadata_column_count <= 0 {
            return Err(SchemaError::conflict(
                "schema_drift",
                "existing mapping has no validated metadata; refusing destructive changes",
            ));
        }
    } else if table_exists {
        return Err(SchemaError::conflict(
            "schema_drift",
            "target table already exists without a ListBridge schema mapping",
        ));
    }

    if table_exists {
        let expected = expected_system_types();
        for (name, ty) in expected {
            match db_columns.get(name) {
                Some(actual) if actual == ty => {}
                Some(actual) => {
                    return Err(SchemaError::conflict(
                        "schema_drift",
                        format!("system column '{name}' has type {actual} instead of {ty}"),
                    ));
                }
                None => {
                    return Err(SchemaError::conflict(
                        "schema_drift",
                        format!("system column '{name}' is missing from target table"),
                    ));
                }
            }
        }
    }

    let mut ddl = Vec::new();
    let mut planned_columns = Vec::new();
    let mut managed_names: BTreeSet<String> =
        SYSTEM_COLUMNS.iter().map(|s| (*s).to_string()).collect();

    if !table_exists {
        ddl.push(DdlStep {
            operation: "create_table".to_string(),
            object_name: target_table.clone(),
            from_type: None,
            to_type: None,
            sql: build_create_table_ddl(&target_schema, &target_table)?,
        });
    }

    let mut warnings = Vec::new();

    for column in &desired {
        let stored_previous = existing.get(&column.graph_field_name);
        if !column.is_included {
            let previous_column_name =
                stored_previous.map(|previous| previous.target_column_name.clone());
            let previous_type = stored_previous.map(|previous| previous.target_type.clone());
            if let Some(previous) = stored_previous
                && db_columns.contains_key(&previous.target_column_name)
            {
                managed_names.insert(previous.target_column_name.clone());
            }
            planned_columns.push(ColumnPlan {
                graph_field_name: column.graph_field_name.clone(),
                display_name: column.display_name.clone(),
                graph_type: column.graph_type.clone(),
                target_column_name: column.target_column_name.clone(),
                target_type: column.target_type.clone(),
                action: "excluded".to_string(),
                previous_column_name,
                previous_type,
                is_sensitive: column.is_sensitive,
                is_included: false,
                display_order: column.display_order,
            });
            continue;
        }
        let previous = stored_previous.filter(|previous| {
            previous.is_included || db_columns.contains_key(&previous.target_column_name)
        });
        let mut action = "keep".to_string();
        let mut previous_column_name = None;
        let mut previous_type = None;

        match previous {
            None => {
                if db_columns.contains_key(&column.target_column_name) {
                    return Err(SchemaError::conflict(
                        "column_conflict",
                        format!(
                            "column '{}' already exists in target table but is not mapped to this Graph field",
                            column.target_column_name
                        ),
                    ));
                }
                action = "add".to_string();
                ddl.push(DdlStep {
                    operation: "add_column".to_string(),
                    object_name: column.target_column_name.clone(),
                    from_type: None,
                    to_type: Some(column.target_type.clone()),
                    sql: build_add_column_ddl(
                        &target_schema,
                        &target_table,
                        &column.target_column_name,
                        &column.target_type,
                    )?,
                });
            }
            Some(prev) => {
                previous_column_name = Some(prev.target_column_name.clone());
                previous_type = Some(prev.target_type.clone());
                let old_column = validate_column_name(&prev.target_column_name)?;
                let old_type = validate_target_type(&prev.target_type)?;
                match db_columns.get(&old_column) {
                    Some(actual) if actual == &old_type => {}
                    Some(actual) => {
                        return Err(SchemaError::conflict(
                            "schema_drift",
                            format!(
                                "mapped column '{old_column}' has type {actual} instead of {old_type}"
                            ),
                        ));
                    }
                    None => {
                        return Err(SchemaError::conflict(
                            "schema_drift",
                            format!("mapped column '{old_column}' is missing from target table"),
                        ));
                    }
                }
                ensure_safe_transition(
                    &column.graph_field_name,
                    &old_type,
                    &column.target_type,
                    "schema evolution",
                )?;

                if prev.target_column_name != column.target_column_name {
                    if db_columns.contains_key(&column.target_column_name) {
                        return Err(SchemaError::conflict(
                            "column_conflict",
                            format!(
                                "cannot rename to existing column '{}'",
                                column.target_column_name
                            ),
                        ));
                    }
                    ddl.push(DdlStep {
                        operation: "rename_column".to_string(),
                        object_name: column.target_column_name.clone(),
                        from_type: None,
                        to_type: None,
                        sql: build_rename_column_ddl(
                            &target_schema,
                            &target_table,
                            &old_column,
                            &column.target_column_name,
                        )?,
                    });
                    action = "rename".to_string();
                }
                if old_type != column.target_type {
                    ddl.push(DdlStep {
                        operation: "alter_type".to_string(),
                        object_name: column.target_column_name.clone(),
                        from_type: Some(old_type),
                        to_type: Some(column.target_type.clone()),
                        sql: build_alter_type_ddl(
                            &target_schema,
                            &target_table,
                            &column.target_column_name,
                            &column.target_type,
                        )?,
                    });
                    action = if action == "rename" {
                        "rename_type_change".to_string()
                    } else {
                        "type_change".to_string()
                    };
                }
            }
        }
        managed_names.insert(column.target_column_name.clone());
        if column.target_type == "JSONB" {
            warnings.push(format!(
                "field '{}' is stored as JSONB to avoid lossy conversion",
                column.graph_field_name
            ));
        }
        planned_columns.push(ColumnPlan {
            graph_field_name: column.graph_field_name.clone(),
            display_name: column.display_name.clone(),
            graph_type: column.graph_type.clone(),
            target_column_name: column.target_column_name.clone(),
            target_type: column.target_type.clone(),
            action,
            previous_column_name,
            previous_type,
            is_sensitive: column.is_sensitive,
            is_included: true,
            display_order: column.display_order,
        });
    }

    for (field_name, prev) in &existing {
        if desired.iter().any(|c| &c.graph_field_name == field_name) {
            continue;
        }
        if !prev.is_included && !db_columns.contains_key(&prev.target_column_name) {
            continue;
        }
        if !metadata_complete {
            return Err(SchemaError::new(
                "incomplete_metadata",
                "refusing to drop columns without complete SharePoint metadata",
            ));
        }
        let old_column = validate_column_name(&prev.target_column_name)?;
        if !db_columns.contains_key(&old_column) {
            return Err(SchemaError::conflict(
                "schema_drift",
                format!("column scheduled for drop '{old_column}' is missing"),
            ));
        }
        managed_names.insert(old_column.clone());
        ddl.push(DdlStep {
            operation: "drop_column".to_string(),
            object_name: old_column.clone(),
            from_type: Some(prev.target_type.clone()),
            to_type: None,
            sql: build_drop_column_ddl(&target_schema, &target_table, &old_column)?,
        });
        planned_columns.push(ColumnPlan {
            graph_field_name: field_name.clone(),
            display_name: None,
            graph_type: prev.graph_type.clone(),
            target_column_name: old_column.clone(),
            target_type: prev.target_type.clone(),
            action: "drop".to_string(),
            previous_column_name: Some(old_column),
            previous_type: Some(prev.target_type.clone()),
            is_sensitive: prev.is_sensitive,
            is_included: false,
            display_order: prev.display_order,
        });
    }

    for name in db_columns.keys() {
        if !managed_names.contains(name) {
            return Err(SchemaError::conflict(
                "column_conflict",
                format!("unmapped column '{name}' exists in target table"),
            ));
        }
    }

    let version = mapping_row.as_ref().map(|m| m.version + 1).unwrap_or(1);
    planned_columns.sort_by(|left, right| {
        left.display_order
            .cmp(&right.display_order)
            .then_with(|| left.graph_field_name.cmp(&right.graph_field_name))
    });
    Ok(SchemaPlan {
        connection_id,
        target_schema,
        target_table,
        source_identity_field: SOURCE_IDENTITY_FIELD.to_string(),
        version,
        create_table: !table_exists,
        metadata_complete,
        metadata_column_count: desired.len(),
        columns: planned_columns,
        ddl,
        warnings,
    })
}

pub async fn apply_plan(
    conn: &mut PgConnection,
    plan: &SchemaPlan,
    actor_user_id: Uuid,
) -> Result<(), SchemaError> {
    if !plan.metadata_complete {
        return Err(SchemaError::new(
            "incomplete_metadata",
            "cannot apply schema changes without complete metadata",
        ));
    }
    for step in &plan.ddl {
        sqlx::raw_sql(sqlx::AssertSqlSafe(step.sql.clone()))
            .execute(&mut *conn)
            .await
            .map_err(|error| {
                SchemaError::internal(format!("schema DDL '{}' failed: {error}", step.operation))
            })?;
    }

    sqlx::query("DELETE FROM sharepoint_column_mappings WHERE connection_id = $1")
        .bind(plan.connection_id)
        .execute(&mut *conn)
        .await
        .map_err(|_| SchemaError::internal("failed to clear old column mappings"))?;

    for column in &plan.columns {
        if column.action == "drop" {
            continue;
        }
        sqlx::query(
            r#"
            INSERT INTO sharepoint_column_mappings (
                connection_id, graph_field_name, target_column_name, graph_type, target_type,
                is_sensitive, is_primary_key, is_included, display_order
            )
            VALUES ($1, $2, $3, $4, $5, $6, false, $7, $8)
            "#,
        )
        .bind(plan.connection_id)
        .bind(&column.graph_field_name)
        .bind(&column.target_column_name)
        .bind(&column.graph_type)
        .bind(&column.target_type)
        .bind(column.is_sensitive)
        .bind(column.is_included)
        .bind(column.display_order)
        .execute(&mut *conn)
        .await
        .map_err(|_| SchemaError::internal("failed to save column mapping"))?;
    }

    sqlx::query("DELETE FROM schema_mappings WHERE connection_id = $1")
        .bind(plan.connection_id)
        .execute(&mut *conn)
        .await
        .map_err(|_| SchemaError::internal("failed to clear old schema mapping"))?;

    sqlx::query(
        r#"
        INSERT INTO schema_mappings (
            connection_id, target_schema, target_table, source_identity_field, version, last_validated_at, metadata_column_count
        )
        VALUES ($1, $2, $3, $4, $5, now(), $6)
        "#,
    )
    .bind(plan.connection_id)
    .bind(&plan.target_schema)
    .bind(&plan.target_table)
    .bind(&plan.source_identity_field)
    .bind(plan.version)
    .bind(plan.metadata_column_count as i32)
    .execute(&mut *conn)
    .await
    .map_err(|_| SchemaError::internal("failed to save schema mapping"))?;

    for step in &plan.ddl {
        sqlx::query(
            r#"
            INSERT INTO schema_changes (
                connection_id, target_schema, target_table, operation, object_name, from_type, to_type, metadata_validated, details
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, true, $8)
            "#,
        )
        .bind(plan.connection_id)
        .bind(&plan.target_schema)
        .bind(&plan.target_table)
        .bind(&step.operation)
        .bind(&step.object_name)
        .bind(&step.from_type)
        .bind(&step.to_type)
        .bind(serde_json::json!({"sql": step.sql}))
        .execute(&mut *conn)
        .await
        .map_err(|_| SchemaError::internal("failed to record schema change"))?;
    }

    let _ = audit::append(
        &mut *conn,
        Some(actor_user_id),
        "schema.applied",
        Some("connection"),
        Some(&plan.connection_id.to_string()),
        Some(&serde_json::json!({
            "target_table": plan.target_table,
            "version": plan.version,
            "ddl_count": plan.ddl.len(),
            "dropped_columns": plan.columns.iter().filter(|c| c.action == "drop").count(),
        })),
    )
    .await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{PlanRequest, resolve_desired_columns};
    use crate::graph::GraphColumn;

    fn column(name: &str, ty: &str) -> GraphColumn {
        GraphColumn {
            name: name.to_string(),
            display_name: None,
            column_type: ty.to_string(),
            read_only: false,
            hidden: false,
        }
    }

    #[test]
    fn rejects_incomplete_metadata_and_unsafe_override() {
        let existing = std::collections::BTreeMap::new();
        let err =
            resolve_desired_columns(&[], &PlanRequest::default(), &existing).expect_err("empty");
        assert_eq!(err.code, "incomplete_metadata");

        let err = resolve_desired_columns(
            &[column("Title", "Text")],
            &PlanRequest {
                target_table: None,
                overrides: vec![super::ColumnOverride {
                    graph_field_name: "Title".into(),
                    target_column_name: None,
                    target_type: Some("BIGINT".into()),
                    is_sensitive: None,
                    is_included: None,
                    display_order: None,
                }],
            },
            &existing,
        )
        .expect_err("unsafe");
        assert_eq!(err.code, "unsafe_type_change");
    }

    #[test]
    fn rejects_collisions_and_reserved_columns() {
        let existing = std::collections::BTreeMap::new();
        let err = resolve_desired_columns(
            &[column("Title", "Text"), column("Notes", "Note")],
            &PlanRequest {
                target_table: None,
                overrides: vec![super::ColumnOverride {
                    graph_field_name: "Notes".into(),
                    target_column_name: Some("title".into()),
                    target_type: None,
                    is_sensitive: None,
                    is_included: None,
                    display_order: None,
                }],
            },
            &existing,
        )
        .expect_err("collision");
        assert_eq!(err.code, "column_name_collision");

        let err = resolve_desired_columns(
            &[column("Title", "Text")],
            &PlanRequest {
                target_table: None,
                overrides: vec![super::ColumnOverride {
                    graph_field_name: "Title".into(),
                    target_column_name: Some("select".into()),
                    target_type: None,
                    is_sensitive: None,
                    is_included: None,
                    display_order: None,
                }],
            },
            &existing,
        )
        .expect_err("reserved");
        assert_eq!(err.code, "invalid_identifier");
    }

    #[test]
    fn preserves_existing_overrides_and_safe_widening() {
        let mut existing = std::collections::BTreeMap::new();
        existing.insert(
            "Title".to_string(),
            super::MappingRow {
                graph_field_name: "Title".to_string(),
                target_column_name: "item_title".to_string(),
                graph_type: "text".to_string(),
                target_type: "TEXT".to_string(),
                is_sensitive: true,
                is_included: true,
                display_order: 0,
            },
        );
        existing.insert(
            "Count".to_string(),
            super::MappingRow {
                graph_field_name: "Count".to_string(),
                target_column_name: "count".to_string(),
                graph_type: "number".to_string(),
                target_type: "TEXT".to_string(),
                is_sensitive: false,
                is_included: true,
                display_order: 1,
            },
        );
        let desired = resolve_desired_columns(
            &[column("Title", "Text"), column("Count", "Number")],
            &PlanRequest::default(),
            &existing,
        )
        .expect("desired");
        assert_eq!(desired[0].target_column_name, "item_title");
        assert!(desired[0].is_sensitive);
        assert_eq!(desired[1].target_type, "TEXT");

        let updated = resolve_desired_columns(
            &[column("Title", "Text"), column("Count", "Number")],
            &PlanRequest {
                target_table: None,
                overrides: vec![
                    super::ColumnOverride {
                        graph_field_name: "Title".into(),
                        target_column_name: None,
                        target_type: None,
                        is_sensitive: Some(false),
                        is_included: None,
                        display_order: None,
                    },
                    super::ColumnOverride {
                        graph_field_name: "Count".into(),
                        target_column_name: None,
                        target_type: None,
                        is_sensitive: Some(true),
                        is_included: None,
                        display_order: None,
                    },
                ],
            },
            &existing,
        )
        .expect("updated");
        assert!(!updated[0].is_sensitive);
        assert!(updated[1].is_sensitive);
    }

    #[test]
    fn keeps_hidden_columns_mapped_and_applies_display_order() {
        let columns = [column("Title", "Text"), column("Count", "Integer")];
        let desired = resolve_desired_columns(
            &columns,
            &PlanRequest {
                target_table: None,
                overrides: vec![
                    super::ColumnOverride {
                        graph_field_name: "Title".into(),
                        target_column_name: None,
                        target_type: None,
                        is_sensitive: Some(true),
                        is_included: Some(false),
                        display_order: Some(1),
                    },
                    super::ColumnOverride {
                        graph_field_name: "Count".into(),
                        target_column_name: None,
                        target_type: None,
                        is_sensitive: None,
                        is_included: Some(true),
                        display_order: Some(0),
                    },
                ],
            },
            &std::collections::BTreeMap::new(),
        )
        .expect("desired mappings");

        assert_eq!(desired[0].graph_field_name, "Title");
        assert!(!desired[0].is_included);
        assert!(desired[0].is_sensitive);
        assert_eq!(desired[0].display_order, 1);
        assert_eq!(desired[1].display_order, 0);
    }
}
