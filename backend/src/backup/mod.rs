use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path as AxumPath, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::get};
use chrono::{DateTime, Utc};
use percent_encoding::percent_decode_str;
use secrecy::{ExposeSecret, SecretString};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{FromRow, PgPool};
use tokio::io::AsyncReadExt;
use tokio_util::io::ReaderStream;
use url::Url;
use uuid::Uuid;

use crate::auth::{AppState, AuthUser, has_permission, require_csrf, require_permission};
use crate::repositories::audit;

const BACKUP_LOCK: &str = "listbridge.backup";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/backups",
            get(list_backups).post(create_backup_handler),
        )
        .route("/api/backups/{id}/download", get(download_backup_handler))
}

#[derive(Debug)]
pub enum BackupError {
    Busy,
    NotFound,
    NotReady,
    Configuration,
    DumpFailed,
    Checksum,
    Io,
    Database,
}

impl IntoResponse for BackupError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Self::Busy => (
                StatusCode::CONFLICT,
                "backup_in_progress",
                "another backup is already running",
            ),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found", "backup not found"),
            Self::NotReady => (
                StatusCode::CONFLICT,
                "backup_not_ready",
                "backup is not completed",
            ),
            Self::Configuration => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "backup_configuration_invalid",
                "backup configuration is invalid",
            ),
            Self::DumpFailed => (
                StatusCode::BAD_GATEWAY,
                "backup_failed",
                "database backup failed",
            ),
            Self::Checksum => (
                StatusCode::CONFLICT,
                "backup_checksum_mismatch",
                "backup checksum verification failed",
            ),
            Self::Io | Self::Database => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "backup operation failed",
            ),
        };
        (status, Json(json!({"error": code, "message": message}))).into_response()
    }
}

#[derive(FromRow)]
struct BackupRow {
    id: Uuid,
    file_name: String,
    storage_path: String,
    size_bytes: Option<i64>,
    checksum_sha256: Option<String>,
    status: String,
    created_by: Option<Uuid>,
    created_at: DateTime<Utc>,
    completed_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Serialize)]
pub struct BackupSummary {
    pub id: Uuid,
    pub file_name: String,
    pub size_bytes: Option<i64>,
    pub checksum_sha256: Option<String>,
    pub status: String,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

impl From<BackupRow> for BackupSummary {
    fn from(row: BackupRow) -> Self {
        Self {
            id: row.id,
            file_name: row.file_name,
            size_bytes: row.size_bytes,
            checksum_sha256: row.checksum_sha256,
            status: row.status,
            created_by: row.created_by,
            created_at: row.created_at,
            completed_at: row.completed_at,
        }
    }
}

struct PgTarget {
    host: String,
    port: u16,
    user: String,
    database: String,
    password: Option<SecretString>,
    sslmode: Option<String>,
}

fn parse_database_url(raw: &str) -> Result<PgTarget, BackupError> {
    let url = Url::parse(raw).map_err(|_| BackupError::Configuration)?;
    if !matches!(url.scheme(), "postgres" | "postgresql") {
        return Err(BackupError::Configuration);
    }
    let host = url.host_str().ok_or(BackupError::Configuration)?;
    let database = percent_decode_str(url.path().trim_start_matches('/'))
        .decode_utf8()
        .map_err(|_| BackupError::Configuration)?
        .into_owned();
    if database.is_empty() || database.contains('/') || url.fragment().is_some() {
        return Err(BackupError::Configuration);
    }
    let mut sslmode = None;
    for (key, value) in url.query_pairs() {
        if key == "sslmode" {
            sslmode = Some(value.to_string());
        } else {
            return Err(BackupError::Configuration);
        }
    }
    Ok(PgTarget {
        host: host.to_string(),
        port: url.port().unwrap_or(5432),
        user: if url.username().is_empty() {
            "postgres".to_string()
        } else {
            percent_decode_str(url.username())
                .decode_utf8()
                .map_err(|_| BackupError::Configuration)?
                .into_owned()
        },
        database: database.to_string(),
        password: url
            .password()
            .map(|value| {
                percent_decode_str(value)
                    .decode_utf8()
                    .map(|decoded| SecretString::from(decoded.into_owned()))
                    .map_err(|_| BackupError::Configuration)
            })
            .transpose()?,
        sslmode,
    })
}

fn backup_dir() -> PathBuf {
    std::env::var("LISTBRIDGE_BACKUP_DIR")
        .ok()
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("backups"))
}

fn database_url() -> Result<SecretString, BackupError> {
    if let Ok(path) = std::env::var("DATABASE_URL_FILE") {
        crate::security::read_secret_file(path).map_err(|_| BackupError::Configuration)
    } else {
        std::env::var("DATABASE_URL")
            .map(SecretString::from)
            .map_err(|_| BackupError::Configuration)
    }
}

async fn prepare_backup_dir(path: &Path) -> Result<(), BackupError> {
    tokio::fs::create_dir_all(path)
        .await
        .map_err(|_| BackupError::Io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
            .await
            .map_err(|_| BackupError::Io)?;
    }
    Ok(())
}

async fn safe_backup_path(directory: &Path, storage_path: &str) -> Result<PathBuf, BackupError> {
    if Path::new(storage_path).is_absolute() {
        return Err(BackupError::NotFound);
    }
    let base = tokio::fs::canonicalize(directory)
        .await
        .map_err(|_| BackupError::NotFound)?;
    let candidate = base.join(storage_path);
    let canonical = tokio::fs::canonicalize(candidate)
        .await
        .map_err(|_| BackupError::NotFound)?;
    if !canonical.starts_with(&base) {
        return Err(BackupError::NotFound);
    }
    Ok(canonical)
}

async fn sha256_file(path: &Path) -> Result<(String, i64), BackupError> {
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|_| BackupError::Io)?;
    let metadata = file.metadata().await.map_err(|_| BackupError::Io)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).await.map_err(|_| BackupError::Io)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok((
        format!("{:x}", hasher.finalize()),
        i64::try_from(metadata.len()).unwrap_or(i64::MAX),
    ))
}

async fn run_pg_dump(target: &PgTarget, output: &Path) -> Result<(), BackupError> {
    let pg_dump = std::env::var("LISTBRIDGE_PG_DUMP").unwrap_or_else(|_| "pg_dump".to_string());
    let timeout_seconds = std::env::var("LISTBRIDGE_BACKUP_TIMEOUT_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| (30..=86_400).contains(value))
        .unwrap_or(1800);
    let mut command = tokio::process::Command::new(pg_dump);
    command
        .kill_on_drop(true)
        .arg("--format=custom")
        .arg("--no-privileges")
        .arg("--file")
        .arg(output)
        .arg("--host")
        .arg(&target.host)
        .arg("--port")
        .arg(target.port.to_string())
        .arg("--username")
        .arg(&target.user)
        .arg(&target.database)
        .env("PGCONNECT_TIMEOUT", "15")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if let Some(password) = &target.password {
        command.env("PGPASSWORD", password.expose_secret());
    }
    if let Some(sslmode) = &target.sslmode {
        command.env("PGSSLMODE", sslmode);
    }
    let result = tokio::time::timeout(Duration::from_secs(timeout_seconds), command.output())
        .await
        .map_err(|_| BackupError::DumpFailed)?
        .map_err(|_| BackupError::DumpFailed)?;
    if !result.status.success() {
        return Err(BackupError::DumpFailed);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(output, std::fs::Permissions::from_mode(0o600))
            .await
            .map_err(|_| BackupError::Io)?;
    }
    Ok(())
}

async fn audit_backup(
    conn: &mut sqlx::PgConnection,
    actor: Option<Uuid>,
    action: &str,
    backup_id: Uuid,
    details: &serde_json::Value,
) -> Result<(), sqlx::Error> {
    if actor.is_some() {
        audit::append(
            conn,
            actor,
            action,
            Some("backup"),
            Some(&backup_id.to_string()),
            Some(details),
        )
        .await?;
    } else {
        audit::append_system(
            conn,
            action,
            Some("backup"),
            Some(&backup_id.to_string()),
            Some(details),
        )
        .await?;
    }
    Ok(())
}

async fn cleanup_stale_backups(pool: &PgPool, directory: &Path) -> Result<(), BackupError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        r#"
        SELECT id, storage_path
        FROM backup_records
        WHERE status = 'running'
          AND created_at < now() - interval '2 hours'
        LIMIT 20
        "#,
    )
    .fetch_all(pool)
    .await
    .map_err(|_| BackupError::Database)?;
    for (id, storage_path) in rows {
        if let Ok(path) = safe_backup_path(directory, &storage_path).await {
            let _ = tokio::fs::remove_file(path).await;
        }
        let _ = sqlx::query(
            "UPDATE backup_records SET status = 'failed', completed_at = now() WHERE id = $1 AND status = 'running'",
        )
        .bind(id)
        .execute(pool)
        .await;
    }
    Ok(())
}

async fn mark_backup_failed(
    pool: &PgPool,
    id: Uuid,
    actor: Option<Uuid>,
    file_name: &str,
) -> Result<(), BackupError> {
    let mut tx = pool.begin().await.map_err(|_| BackupError::Database)?;
    sqlx::query("UPDATE backup_records SET status = 'failed', completed_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| BackupError::Database)?;
    audit_backup(
        &mut tx,
        actor,
        "backup.failed",
        id,
        &json!({"file_name": file_name}),
    )
    .await
    .map_err(|_| BackupError::Database)?;
    tx.commit().await.map_err(|_| BackupError::Database)?;
    Ok(())
}

async fn run_backup_locked(
    pool: &PgPool,
    directory: &Path,
    target: &PgTarget,
    actor: Option<Uuid>,
) -> Result<BackupSummary, BackupError> {
    let stamp = Utc::now().format("%Y%m%dT%H%M%SZ");
    let file_name = format!(
        "listbridge-{stamp}-{}.dump",
        &Uuid::new_v4().simple().to_string()[..8]
    );
    let file_path = directory.join(&file_name);
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO backup_records (file_name, storage_path, status, created_by) VALUES ($1, $1, 'running', $2) RETURNING id",
    )
    .bind(&file_name)
    .bind(actor)
    .fetch_one(pool)
    .await
    .map_err(|_| BackupError::Database)?;

    if let Err(err) = run_pg_dump(target, &file_path).await {
        let _ = tokio::fs::remove_file(&file_path).await;
        let _ = mark_backup_failed(pool, id, actor, &file_name).await;
        return Err(err);
    }

    let (checksum, size) = match sha256_file(&file_path).await {
        Ok(result) => result,
        Err(err) => {
            let _ = tokio::fs::remove_file(&file_path).await;
            let _ = mark_backup_failed(pool, id, actor, &file_name).await;
            return Err(err);
        }
    };
    let mut tx = pool.begin().await.map_err(|_| BackupError::Database)?;
    let row: BackupRow = sqlx::query_as(
        r#"
        UPDATE backup_records
        SET size_bytes = $2, checksum_sha256 = $3, status = 'completed', completed_at = now()
        WHERE id = $1
        RETURNING id, file_name, storage_path, size_bytes, checksum_sha256, status, created_by, created_at, completed_at
        "#,
    )
    .bind(id)
    .bind(size)
    .bind(&checksum)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| BackupError::Database)?;
    audit_backup(
        &mut tx,
        actor,
        "backup.created",
        id,
        &json!({"file_name": file_name, "size_bytes": size, "checksum_sha256": checksum}),
    )
    .await
    .map_err(|_| BackupError::Database)?;
    tx.commit().await.map_err(|_| BackupError::Database)?;
    Ok(row.into())
}

pub async fn create_backup(
    pool: &PgPool,
    directory: &Path,
    database_url: &str,
    actor: Option<Uuid>,
) -> Result<BackupSummary, BackupError> {
    let target = parse_database_url(database_url)?;
    prepare_backup_dir(directory).await?;
    let mut lock_conn = pool.acquire().await.map_err(|_| BackupError::Database)?;
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtext($1)::bigint)")
        .bind(BACKUP_LOCK)
        .fetch_one(&mut *lock_conn)
        .await
        .map_err(|_| BackupError::Database)?;
    if !locked {
        return Err(BackupError::Busy);
    }
    let result = async {
        cleanup_stale_backups(pool, directory).await?;
        run_backup_locked(pool, directory, &target, actor).await
    }
    .await;
    let _ = sqlx::query("SELECT pg_advisory_unlock(hashtext($1)::bigint)")
        .bind(BACKUP_LOCK)
        .execute(&mut *lock_conn)
        .await;
    result
}

async fn list_backups(State(state): State<AppState>, user: AuthUser) -> Response {
    if !has_permission(&user, "backup.create") && !has_permission(&user, "backup.download") {
        return (StatusCode::FORBIDDEN, Json(json!({"error": "forbidden"}))).into_response();
    }
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => return BackupError::Database.into_response(),
    };
    let rows: Vec<BackupRow> = match sqlx::query_as(
        r#"
        SELECT id, file_name, storage_path, size_bytes, checksum_sha256, status, created_by, created_at, completed_at
        FROM backup_records
        ORDER BY created_at DESC
        LIMIT 50
        "#,
    )
    .fetch_all(&mut *conn)
    .await
    {
        Ok(rows) => rows,
        Err(_) => return BackupError::Database.into_response(),
    };
    Json(
        rows.into_iter()
            .map(BackupSummary::from)
            .collect::<Vec<_>>(),
    )
    .into_response()
}

async fn create_backup_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
) -> Response {
    if let Err(response) = require_permission(&user, "backup.create") {
        return response;
    }
    if let Err(response) = require_csrf(&headers, &user) {
        return response;
    }
    let database_url = match database_url() {
        Ok(url) => url,
        Err(err) => return err.into_response(),
    };
    match create_backup(
        &state.pool,
        &backup_dir(),
        database_url.expose_secret(),
        Some(user.id),
    )
    .await
    {
        Ok(summary) => (StatusCode::CREATED, Json(summary)).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn download_backup_handler(
    State(state): State<AppState>,
    user: AuthUser,
    AxumPath(id): AxumPath<Uuid>,
) -> Response {
    if let Err(response) = require_permission(&user, "backup.download") {
        return response;
    }
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => return BackupError::Database.into_response(),
    };
    let row: Option<BackupRow> = match sqlx::query_as(
        r#"
        SELECT id, file_name, storage_path, size_bytes, checksum_sha256, status, created_by, created_at, completed_at
        FROM backup_records
        WHERE id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    {
        Ok(row) => row,
        Err(_) => return BackupError::Database.into_response(),
    };
    let Some(row) = row else {
        return BackupError::NotFound.into_response();
    };
    drop(conn);
    if row.status != "completed" || row.checksum_sha256.is_none() {
        return BackupError::NotReady.into_response();
    }
    let canonical = match safe_backup_path(&backup_dir(), &row.storage_path).await {
        Ok(path) => path,
        Err(err) => return err.into_response(),
    };
    let metadata = match tokio::fs::metadata(&canonical).await {
        Ok(metadata) if metadata.is_file() => metadata,
        _ => return BackupError::NotFound.into_response(),
    };
    if row.size_bytes != Some(i64::try_from(metadata.len()).unwrap_or(i64::MAX)) {
        return BackupError::NotReady.into_response();
    }
    let (checksum, _) = match sha256_file(&canonical).await {
        Ok(checksum) => checksum,
        Err(err) => return err.into_response(),
    };
    if row.checksum_sha256.as_deref() != Some(checksum.as_str()) {
        return BackupError::Checksum.into_response();
    }
    if let Ok(mut conn) = state.pool.acquire().await {
        let _ = audit::append(
            &mut conn,
            Some(user.id),
            "backup.downloaded",
            Some("backup"),
            Some(&id.to_string()),
            Some(&json!({"file_name": row.file_name, "size_bytes": metadata.len()})),
        )
        .await;
    }
    let file = match tokio::fs::File::open(&canonical).await {
        Ok(file) => file,
        Err(_) => return BackupError::NotFound.into_response(),
    };
    let safe_name: String = row
        .file_name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect();
    let mut response = Response::new(Body::from_stream(ReaderStream::new(file)));
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!("attachment; filename=\"{safe_name}\""))
            .unwrap_or(HeaderValue::from_static("attachment")),
    );
    if let Ok(value) = HeaderValue::from_str(&metadata.len().to_string()) {
        headers.insert(CONTENT_LENGTH, value);
    }
    if let Some(checksum) = &row.checksum_sha256
        && let Ok(value) = HeaderValue::from_str(checksum)
    {
        headers.insert("x-checksum-sha256", value);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::{BackupError, parse_database_url, safe_backup_path};
    use secrecy::ExposeSecret;
    use uuid::Uuid;

    #[test]
    fn parses_postgres_urls_without_exposing_them() {
        let target = parse_database_url(
            "postgres://listbridge:secret@postgres:5432/listbridge?sslmode=require",
        )
        .expect("parse");
        assert_eq!(target.host, "postgres");
        assert_eq!(target.port, 5432);
        assert_eq!(target.user, "listbridge");
        assert_eq!(target.database, "listbridge");
        assert_eq!(target.sslmode.as_deref(), Some("require"));
        assert_eq!(
            target.password.as_ref().map(|value| value.expose_secret()),
            Some("secret")
        );
    }

    #[test]
    fn decodes_reserved_characters_in_postgres_credentials() {
        let target =
            parse_database_url("postgres://list%40bridge:p%40ss%3Aword@postgres:5432/listbridge")
                .expect("parse encoded credentials");
        assert_eq!(target.user, "list@bridge");
        assert_eq!(
            target.password.as_ref().map(|value| value.expose_secret()),
            Some("p@ss:word")
        );
    }

    #[test]
    fn rejects_non_postgres_and_incomplete_urls() {
        assert!(matches!(
            parse_database_url("https://example.test/db"),
            Err(BackupError::Configuration)
        ));
        assert!(matches!(
            parse_database_url("postgres://user@host:5432"),
            Err(BackupError::Configuration)
        ));
    }

    #[tokio::test]
    async fn rejects_backup_path_traversal_and_absolute_paths() {
        let directory = std::env::temp_dir().join(format!("lb-backup-{}", Uuid::new_v4()));
        tokio::fs::create_dir_all(&directory)
            .await
            .expect("create temp dir");
        tokio::fs::write(directory.join("ok.dump"), b"x")
            .await
            .expect("write file");
        assert!(safe_backup_path(&directory, "ok.dump").await.is_ok());
        assert!(matches!(
            safe_backup_path(&directory, "../escape").await,
            Err(BackupError::NotFound)
        ));
        assert!(matches!(
            safe_backup_path(&directory, "/etc/passwd").await,
            Err(BackupError::NotFound)
        ));
        tokio::fs::remove_dir_all(directory)
            .await
            .expect("remove temp dir");
    }
}
