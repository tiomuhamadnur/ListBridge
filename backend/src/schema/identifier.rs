use std::collections::BTreeSet;

use super::SchemaError;

pub const SYSTEM_COLUMNS: [&str; 5] = [
    "sharepoint_item_id",
    "created_at",
    "modified_at",
    "synced_at",
    "is_deleted",
];

pub const INTERNAL_TABLES: [&str; 22] = [
    "users",
    "roles",
    "permissions",
    "role_permissions",
    "user_roles",
    "sessions",
    "login_attempts",
    "sharepoint_connections",
    "sharepoint_column_mappings",
    "schema_mappings",
    "schema_changes",
    "sync_schedules",
    "sync_states",
    "sync_jobs",
    "sync_runs",
    "sync_run_errors",
    "audit_logs",
    "app_settings",
    "notification_channels",
    "notification_events",
    "backup_records",
    "_sqlx_migrations",
];

const RESERVED_WORDS: [&str; 135] = [
    "all",
    "alter",
    "and",
    "any",
    "array",
    "as",
    "asc",
    "between",
    "bigint",
    "bigserial",
    "bit",
    "boolean",
    "box",
    "by",
    "bytea",
    "case",
    "cast",
    "char",
    "character",
    "check",
    "circle",
    "cidr",
    "column",
    "concurrently",
    "create",
    "cross",
    "current_date",
    "current_time",
    "current_timestamp",
    "current_user",
    "date",
    "default",
    "delete",
    "desc",
    "distinct",
    "do",
    "double",
    "drop",
    "else",
    "end",
    "exists",
    "false",
    "for",
    "foreign",
    "from",
    "full",
    "function",
    "grant",
    "group",
    "having",
    "if",
    "ilike",
    "in",
    "index",
    "inet",
    "inner",
    "insert",
    "int",
    "integer",
    "interval",
    "into",
    "is",
    "join",
    "json",
    "jsonb",
    "key",
    "left",
    "like",
    "limit",
    "line",
    "lock",
    "macaddr",
    "money",
    "natural",
    "not",
    "null",
    "numeric",
    "offset",
    "oid",
    "on",
    "only",
    "or",
    "order",
    "outer",
    "over",
    "partition",
    "path",
    "point",
    "polygon",
    "precision",
    "primary",
    "real",
    "recursive",
    "references",
    "regclass",
    "return",
    "revoke",
    "right",
    "row",
    "rows",
    "schema",
    "select",
    "sequence",
    "session_user",
    "set",
    "share",
    "smallint",
    "some",
    "table",
    "text",
    "then",
    "time",
    "timestamp",
    "timestamptz",
    "to",
    "transaction",
    "trigger",
    "true",
    "type",
    "union",
    "unique",
    "unknown",
    "update",
    "using",
    "values",
    "varchar",
    "varying",
    "view",
    "void",
    "when",
    "where",
    "while",
    "window",
    "with",
    "xml",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentifierRules {
    pub reserved_words: Vec<&'static str>,
    pub system_columns: Vec<&'static str>,
    pub internal_tables: Vec<&'static str>,
}

pub fn identifier_rules() -> IdentifierRules {
    IdentifierRules {
        reserved_words: RESERVED_WORDS.to_vec(),
        system_columns: SYSTEM_COLUMNS.to_vec(),
        internal_tables: INTERNAL_TABLES.to_vec(),
    }
}

pub fn is_reserved(name: &str) -> bool {
    RESERVED_WORDS.contains(&name)
}

pub fn is_system_column(name: &str) -> bool {
    SYSTEM_COLUMNS.contains(&name)
}

pub fn is_internal_table(name: &str) -> bool {
    INTERNAL_TABLES.contains(&name)
}

pub fn is_valid_identifier(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 63 {
        return false;
    }
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first == b'_') {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}

fn transliterate(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_underscore = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_underscore = false;
        } else if !last_underscore {
            out.push('_');
            last_underscore = true;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    let mut bounded: String = trimmed.chars().take(48).collect();
    while bounded.ends_with('_') {
        bounded.pop();
    }
    if bounded.is_empty() || bounded.as_bytes()[0].is_ascii_digit() {
        bounded = format!("c_{bounded}");
    }
    bounded
}

fn unique_name(base: String, used: &mut BTreeSet<String>) -> String {
    if !used.contains(&base) {
        used.insert(base.clone());
        return base;
    }
    let stem: String = base.chars().take(56).collect();
    let mut suffix = 2u32;
    loop {
        let candidate = format!("{stem}_{suffix}");
        if !used.contains(&candidate) {
            used.insert(candidate.clone());
            return candidate;
        }
        suffix += 1;
    }
}

pub fn normalize_column_name(
    raw: &str,
    used: &mut BTreeSet<String>,
) -> Result<String, SchemaError> {
    let mut base = transliterate(raw);
    if is_system_column(&base) {
        base = format!("sp_{base}");
    } else if is_reserved(&base) {
        base = format!("col_{base}");
    }
    let name = unique_name(base, used);
    if !is_valid_identifier(&name) || is_reserved(&name) || is_system_column(&name) {
        return Err(SchemaError::invalid_identifier("column", raw));
    }
    Ok(name)
}

pub fn validate_column_name(raw: &str) -> Result<String, SchemaError> {
    if !is_valid_identifier(raw) || is_reserved(raw) || is_system_column(raw) {
        return Err(SchemaError::invalid_identifier("column", raw));
    }
    Ok(raw.to_string())
}

pub fn propose_table_name(raw: &str) -> Result<String, SchemaError> {
    let normalized = transliterate(raw);
    let candidate = if normalized.starts_with("sp_") {
        normalized
    } else {
        format!("sp_{normalized}")
    };
    if !is_valid_identifier(&candidate) || is_reserved(&candidate) || is_internal_table(&candidate)
    {
        return Err(SchemaError::invalid_identifier("table", raw));
    }
    Ok(candidate)
}

pub fn validate_table_name(raw: &str) -> Result<String, SchemaError> {
    if !is_valid_identifier(raw) || is_reserved(raw) || is_internal_table(raw) {
        return Err(SchemaError::invalid_identifier("table", raw));
    }
    Ok(raw.to_string())
}

pub fn validate_schema_name(raw: &str) -> Result<String, SchemaError> {
    if raw != "public" {
        return Err(SchemaError::new(
            "unsupported_schema",
            "only the public target schema is supported",
        ));
    }
    Ok("public".to_string())
}

pub fn quote_ident(name: &str) -> Result<String, SchemaError> {
    if !is_valid_identifier(name)
        || name.contains("\"")
        || name.contains('\'')
        || name.contains('\\')
    {
        return Err(SchemaError::invalid_identifier("sql", name));
    }
    Ok(format!("\"{name}\""))
}

pub fn qualified_table(schema: &str, table: &str) -> Result<String, SchemaError> {
    Ok(format!(
        "{}.{}",
        quote_ident(&validate_schema_name(schema)?)?,
        quote_ident(&validate_table_name(table)?)?
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        normalize_column_name, propose_table_name, quote_ident, validate_column_name,
        validate_schema_name, validate_table_name,
    };
    use std::collections::BTreeSet;

    #[test]
    fn normalize_produces_lowercase_snake_case_and_collision_suffixes() {
        let mut used = BTreeSet::new();
        let first = normalize_column_name("Asset Tag", &mut used).expect("first");
        let second = normalize_column_name("Asset  Tag", &mut used).expect("second");
        assert_eq!(first, "asset_tag");
        assert_eq!(second, "asset_tag_2");
        assert_eq!(
            normalize_column_name("123 Code", &mut used).expect("third"),
            "c_123_code"
        );
    }

    #[test]
    fn system_and_reserved_columns_are_prefixed() {
        let mut used = BTreeSet::new();
        assert_eq!(
            normalize_column_name("created_at", &mut used).expect("system"),
            "sp_created_at"
        );
        assert_eq!(
            normalize_column_name("Select", &mut used).expect("reserved"),
            "col_select"
        );
        assert!(validate_column_name("sharepoint_item_id").is_err());
        assert!(validate_column_name("select").is_err());
    }

    #[test]
    fn injection_and_internal_table_names_are_rejected() {
        assert!(quote_ident("a\"; DROP TABLE users; --").is_err());
        assert!(validate_table_name("users").is_err());
        assert!(validate_table_name("_sqlx_migrations").is_err());
        assert!(validate_schema_name("public; DROP SCHEMA public").is_err());
        assert_eq!(
            propose_table_name("Signal Assets").expect("table"),
            "sp_signal_assets"
        );
        assert_eq!(
            quote_ident("sp_signal_assets").expect("quote"),
            "\"sp_signal_assets\""
        );
    }
}
