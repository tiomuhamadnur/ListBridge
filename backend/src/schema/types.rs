use serde::{Deserialize, Serialize};

use super::SchemaError;

pub const ALLOWED_TARGET_TYPES: &[&str] = &[
    "TEXT",
    "VARCHAR",
    "CHAR",
    "SMALLINT",
    "INTEGER",
    "BOOLEAN",
    "BIGINT",
    "NUMERIC",
    "REAL",
    "DOUBLE PRECISION",
    "MONEY",
    "OID",
    "DATE",
    "TIME",
    "TIMETZ",
    "TIMESTAMP",
    "TIMESTAMPTZ",
    "INTERVAL",
    "UUID",
    "JSON",
    "JSONB",
    "XML",
    "BYTEA",
    "INET",
    "CIDR",
    "MACADDR",
    "MACADDR8",
    "POINT",
    "LINE",
    "LSEG",
    "BOX",
    "PATH",
    "POLYGON",
    "CIRCLE",
    "INT4RANGE",
    "INT8RANGE",
    "NUMRANGE",
    "TSRANGE",
    "TSTZRANGE",
    "DATERANGE",
    "TSVECTOR",
    "TSQUERY",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeMapping {
    pub graph_type: String,
    pub target_type: String,
    pub complex: bool,
}

pub fn map_graph_type(graph_type: &str) -> TypeMapping {
    let normalized = graph_type.trim().to_ascii_lowercase();
    let target_type = match normalized.as_str() {
        "text" | "note" | "choice" | "string" | "singleline" | "multiline" => "TEXT",
        "boolean" | "bool" | "yesno" => "BOOLEAN",
        "integer" | "int" | "counter" => "BIGINT",
        "number" | "currency" => "NUMERIC",
        "datetime" | "date" | "time" => "TIMESTAMPTZ",
        _ => "JSONB",
    };
    TypeMapping {
        graph_type: graph_type.to_string(),
        target_type: target_type.to_string(),
        complex: target_type == "JSONB",
    }
}

pub fn validate_target_type(raw: &str) -> Result<String, SchemaError> {
    let normalized = raw.trim().to_ascii_uppercase();
    if ALLOWED_TARGET_TYPES.contains(&normalized.as_str()) {
        Ok(normalized)
    } else {
        Err(SchemaError::new(
            "unsupported_target_type",
            format!("target type '{raw}' is not in the safe allowlist"),
        ))
    }
}

pub fn is_safe_transition(from: &str, to: &str) -> bool {
    let from = from.trim().to_ascii_uppercase();
    let to = to.trim().to_ascii_uppercase();
    if from == to {
        return true;
    }
    matches!(
        (from.as_str(), to.as_str()),
        ("SMALLINT", "INTEGER")
            | ("SMALLINT", "BIGINT")
            | ("SMALLINT", "NUMERIC")
            | ("INTEGER", "BIGINT")
            | ("INTEGER", "NUMERIC")
            | ("BIGINT", "NUMERIC")
            | ("BIGINT", "TEXT")
            | ("NUMERIC", "TEXT")
            | ("BOOLEAN", "TEXT")
            | ("DATE", "TEXT")
            | ("TIME", "TEXT")
            | ("TIMESTAMP", "TEXT")
            | ("TIMESTAMPTZ", "TEXT")
            | ("UUID", "TEXT")
            | ("DOUBLE PRECISION", "TEXT")
            | ("TIMESTAMPTZ", "TIMESTAMP")
    )
}

pub fn ensure_safe_transition(
    graph_field_name: &str,
    from: &str,
    to: &str,
    context: &str,
) -> Result<(), SchemaError> {
    let from = validate_target_type(from)?;
    let to = validate_target_type(to)?;
    if is_safe_transition(&from, &to) {
        return Ok(());
    }
    Err(SchemaError::new(
        "unsafe_type_change",
        format!(
            "{context}: unsafe type change for '{graph_field_name}' from {from} to {to}; cast cannot be verified as lossless"
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::{ensure_safe_transition, is_safe_transition, map_graph_type, validate_target_type};

    #[test]
    fn maps_simple_and_complex_types_deterministically() {
        assert_eq!(map_graph_type("Text").target_type, "TEXT");
        assert_eq!(map_graph_type("Boolean").target_type, "BOOLEAN");
        assert_eq!(map_graph_type("Integer").target_type, "BIGINT");
        assert_eq!(map_graph_type("Currency").target_type, "NUMERIC");
        assert_eq!(map_graph_type("DateTime").target_type, "TIMESTAMPTZ");
        assert!(map_graph_type("Lookup").complex);
        assert_eq!(map_graph_type("Lookup").target_type, "JSONB");
        assert_eq!(map_graph_type("FutureType").target_type, "JSONB");
    }

    #[test]
    fn rejects_unsafe_transitions_and_unknown_types() {
        assert!(is_safe_transition("BIGINT", "NUMERIC"));
        assert!(is_safe_transition("NUMERIC", "TEXT"));
        assert!(is_safe_transition("TIMESTAMPTZ", "TIMESTAMP"));
        assert!(!is_safe_transition("TIMESTAMP", "TIMESTAMPTZ"));
        assert!(!is_safe_transition("TEXT", "BIGINT"));
        assert!(!is_safe_transition("JSONB", "TEXT"));
        assert!(!is_safe_transition("NUMERIC", "DOUBLE PRECISION"));
        assert!(validate_target_type("bytea").is_ok());
        assert_eq!(validate_target_type("bytea").unwrap(), "BYTEA");
        assert!(validate_target_type("serial").is_err());
        let err =
            ensure_safe_transition("Title", "TEXT", "BIGINT", "override").expect_err("unsafe");
        assert_eq!(err.code, "unsafe_type_change");
    }
}
