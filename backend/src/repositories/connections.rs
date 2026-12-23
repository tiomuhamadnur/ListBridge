use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::security::EncryptedCredential;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ConnectionSummary {
    pub id: Uuid,
    pub name: String,
    pub site_url: String,
    pub list_id: String,
    pub tenant_id: Option<String>,
    pub is_enabled: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub struct NewConnection<'a> {
    pub name: &'a str,
    pub site_url: &'a str,
    pub list_id: &'a str,
    pub tenant_id: Option<&'a str>,
    pub client_id: &'a str,
}

pub async fn create(
    conn: &mut sqlx::PgConnection,
    new: &NewConnection<'_>,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        INSERT INTO sharepoint_connections (name, site_url, list_id, tenant_id, client_id)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id
        "#,
    )
    .bind(new.name)
    .bind(new.site_url)
    .bind(new.list_id)
    .bind(new.tenant_id)
    .bind(new.client_id)
    .fetch_one(&mut *conn)
    .await
}

pub async fn create_with_credential(
    conn: &mut sqlx::PgConnection,
    new: &NewConnection<'_>,
    credential: &EncryptedCredential,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        INSERT INTO sharepoint_connections (
            name, site_url, list_id, tenant_id, client_id,
            credential_ciphertext, credential_nonce, credential_tag, key_version
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING id
        "#,
    )
    .bind(new.name)
    .bind(new.site_url)
    .bind(new.list_id)
    .bind(new.tenant_id)
    .bind(new.client_id)
    .bind(credential.ciphertext.as_slice())
    .bind(credential.nonce.as_slice())
    .bind(credential.tag.as_slice())
    .bind(credential.key_version.as_str())
    .fetch_one(&mut *conn)
    .await
}

#[derive(FromRow)]
struct CredentialRow {
    credential_ciphertext: Vec<u8>,
    credential_nonce: Vec<u8>,
    credential_tag: Vec<u8>,
    key_version: String,
}

pub async fn load_credential(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Option<EncryptedCredential>, sqlx::Error> {
    let row = sqlx::query_as::<_, CredentialRow>(
        r#"
        SELECT credential_ciphertext, credential_nonce, credential_tag, key_version
        FROM sharepoint_connections
        WHERE id = $1 AND credential_ciphertext IS NOT NULL
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    Ok(row.map(|record| EncryptedCredential {
        ciphertext: record.credential_ciphertext,
        nonce: record.credential_nonce,
        tag: record.credential_tag,
        key_version: record.key_version,
    }))
}

pub async fn list(conn: &mut sqlx::PgConnection) -> Result<Vec<ConnectionSummary>, sqlx::Error> {
    sqlx::query_as::<_, ConnectionSummary>(
        r#"
        SELECT id, name, site_url, list_id, tenant_id, is_enabled, created_at, updated_at
        FROM sharepoint_connections
        ORDER BY name
        "#,
    )
    .fetch_all(&mut *conn)
    .await
}

pub async fn get(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Option<ConnectionSummary>, sqlx::Error> {
    sqlx::query_as::<_, ConnectionSummary>(
        r#"
        SELECT id, name, site_url, list_id, tenant_id, is_enabled, created_at, updated_at
        FROM sharepoint_connections
        WHERE id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

pub async fn set_enabled(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
    enabled: bool,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query("UPDATE sharepoint_connections SET is_enabled = $1 WHERE id = $2")
        .bind(enabled)
        .bind(id)
        .execute(&mut *conn)
        .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn update(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
    name: &str,
    credential: Option<&EncryptedCredential>,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        r#"
        UPDATE sharepoint_connections
        SET name = $2,
            credential_ciphertext = COALESCE($3, credential_ciphertext),
            credential_nonce = COALESCE($4, credential_nonce),
            credential_tag = COALESCE($5, credential_tag),
            key_version = COALESCE($6, key_version)
        WHERE id = $1
        "#,
    )
    .bind(id)
    .bind(name)
    .bind(credential.map(|value| value.ciphertext.as_slice()))
    .bind(credential.map(|value| value.nonce.as_slice()))
    .bind(credential.map(|value| value.tag.as_slice()))
    .bind(credential.map(|value| value.key_version.as_str()))
    .execute(&mut *conn)
    .await?;
    Ok(result.rows_affected() == 1)
}
