use std::fmt::Debug;
use std::sync::{Mutex, OnceLock};

use chrono::{DateTime, Utc};
use serde_json::{Map, Value};
use sqlx::{PgPool, Postgres, QueryBuilder};
use tokio::sync::mpsc;
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::prelude::*;

const LOG_BUFFER: usize = 2048;
const BATCH_SIZE: usize = 100;
const MAX_MESSAGE_CHARS: usize = 2000;
const MAX_FIELD_CHARS: usize = 1000;
const MAX_FIELDS: usize = 40;
const TELEMETRY_TARGET: &str = "listbridge::telemetry";

struct CapturedLog {
    created_at: DateTime<Utc>,
    level: String,
    source: String,
    component: String,
    message: String,
    fields: Value,
}

static SENDER: OnceLock<mpsc::Sender<CapturedLog>> = OnceLock::new();
static RECEIVER: Mutex<Option<mpsc::Receiver<CapturedLog>>> = Mutex::new(None);

struct CaptureLayer {
    source: String,
}

fn truncate_text(value: &str, max_chars: usize) -> String {
    if value.chars().count() > max_chars {
        let mut truncated: String = value.chars().take(max_chars).collect();
        truncated.push('…');
        truncated
    } else {
        value.to_string()
    }
}

fn is_sensitive_key(key: &str) -> bool {
    let lowered = key.to_ascii_lowercase();
    [
        "password",
        "secret",
        "token",
        "authorization",
        "cookie",
        "credential",
    ]
    .iter()
    .any(|needle| lowered.contains(needle))
}

#[derive(Default)]
struct FieldVisitor {
    message: Option<String>,
    fields: Map<String, Value>,
}

impl FieldVisitor {
    fn insert_field(&mut self, field: &Field, value: Value) {
        let name = field.name();
        if name == "message" {
            if let Some(text) = value.as_str() {
                self.message = Some(truncate_text(text, MAX_MESSAGE_CHARS));
            } else {
                self.message = Some(truncate_text(&value.to_string(), MAX_MESSAGE_CHARS));
            }
            return;
        }
        if self.fields.len() >= MAX_FIELDS {
            return;
        }
        if is_sensitive_key(name) {
            self.fields
                .insert(name.to_string(), Value::String("[REDACTED]".to_string()));
        } else {
            self.fields.insert(name.to_string(), value);
        }
    }
}

impl Visit for FieldVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.insert_field(field, Value::String(truncate_text(value, MAX_FIELD_CHARS)));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert_field(field, Value::from(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert_field(field, Value::from(value));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.insert_field(field, Value::from(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert_field(field, Value::from(value));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let rendered = format!("{value:?}");
        self.insert_field(
            field,
            Value::String(truncate_text(&rendered, MAX_FIELD_CHARS)),
        );
    }
}

impl<S: Subscriber> Layer<S> for CaptureLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let metadata = event.metadata();
        if metadata.target().starts_with(TELEMETRY_TARGET) {
            return;
        }
        let mut visitor = FieldVisitor::default();
        event.record(&mut visitor);
        let message = visitor
            .message
            .unwrap_or_else(|| metadata.name().to_string());
        let log = CapturedLog {
            created_at: Utc::now(),
            level: metadata.level().as_str().to_ascii_lowercase(),
            source: self.source.clone(),
            component: truncate_text(metadata.target(), 200),
            message: truncate_text(&message, MAX_MESSAGE_CHARS),
            fields: Value::Object(visitor.fields),
        };
        if let Some(sender) = SENDER.get() {
            let _ = sender.try_send(log);
        }
    }
}

pub fn init(log_level: &str, role: &str) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(log_level));
    if matches!(role, "web" | "worker") {
        let (sender, receiver) = mpsc::channel(LOG_BUFFER);
        if SENDER.set(sender).is_ok()
            && let Ok(mut guard) = RECEIVER.lock()
        {
            *guard = Some(receiver);
        }
        let source = role.to_string();
        let subscriber = tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer().json().with_target(true))
            .with(CaptureLayer { source });
        let _ = tracing::subscriber::set_global_default(subscriber);
    } else {
        let _ = tracing::subscriber::set_global_default(
            tracing_subscriber::fmt()
                .json()
                .with_env_filter(filter)
                .with_target(true)
                .finish(),
        );
    }
}

pub fn start_db_writer(pool: PgPool) {
    let receiver = RECEIVER.lock().ok().and_then(|mut guard| guard.take());
    let Some(mut receiver) = receiver else {
        return;
    };
    tokio::spawn(async move {
        while let Some(first) = receiver.recv().await {
            let mut batch = vec![first];
            while batch.len() < BATCH_SIZE {
                match receiver.try_recv() {
                    Ok(log) => batch.push(log),
                    Err(_) => break,
                }
            }
            if let Err(error) = write_batch(&pool, &batch).await {
                tracing::warn!(
                    target: TELEMETRY_TARGET,
                    error = %error,
                    "failed to persist system logs"
                );
            }
        }
    });
}

async fn write_batch(pool: &PgPool, logs: &[CapturedLog]) -> Result<(), sqlx::Error> {
    let mut query: QueryBuilder<Postgres> = QueryBuilder::new(
        "INSERT INTO system_logs (created_at, level, source, component, message, fields) ",
    );
    query.push_values(logs, |mut row, log| {
        row.push_bind(log.created_at)
            .push_bind(&log.level)
            .push_bind(&log.source)
            .push_bind(&log.component)
            .push_bind(&log.message)
            .push_bind(&log.fields);
    });
    query.build().execute(pool).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{is_sensitive_key, truncate_text};

    #[test]
    fn truncation_is_utf8_safe() {
        let text = "é".repeat(50);
        let result = truncate_text(&text, 10);
        assert_eq!(result.chars().filter(|c| *c == 'é').count(), 10);
        assert!(result.ends_with('…'));
    }

    #[test]
    fn sensitive_field_names_are_detected() {
        assert!(is_sensitive_key("password"));
        assert!(is_sensitive_key("access_token"));
        assert!(is_sensitive_key("Authorization"));
        assert!(!is_sensitive_key("connection_id"));
    }
}
