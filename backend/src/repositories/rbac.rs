use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct RoleRecord {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub is_system: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PermissionRecord {
    pub code: String,
    pub description: Option<String>,
}

pub const PERMISSIONS: &[(&str, &str)] = &[
    ("dashboard.read", "Read dashboard summaries"),
    ("connections.read", "Read SharePoint connection metadata"),
    ("connections.create", "Create SharePoint connections"),
    ("connections.update", "Update SharePoint connections"),
    ("connections.delete", "Delete SharePoint connections"),
    ("connections.test", "Test SharePoint connections"),
    ("schema.manage", "Manage dynamic target schemas"),
    ("sync.run", "Trigger synchronization runs"),
    ("sync.pause", "Pause or resume schedules"),
    ("logs.read", "Read synchronization logs"),
    ("audit.read", "Read audit logs"),
    ("users.manage", "Manage application users"),
    ("roles.manage", "Manage roles and permissions"),
    ("settings.manage", "Manage global settings"),
    ("notifications.manage", "Manage notification channels"),
    ("backup.create", "Create manual backups"),
    ("backup.download", "Download manual backups"),
];

pub async fn ensure_system_rbac(conn: &mut sqlx::PgConnection) -> Result<(), sqlx::Error> {
    let role_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO roles (name, description, is_system)
        VALUES ('superadmin', 'Full system access', true)
        ON CONFLICT (name) DO UPDATE SET is_system = true, updated_at = now()
        RETURNING id
        "#,
    )
    .fetch_one(&mut *conn)
    .await?;

    for (code, description) in PERMISSIONS {
        sqlx::query(
            r#"
            INSERT INTO permissions (code, description)
            VALUES ($1, $2)
            ON CONFLICT (code) DO NOTHING
            "#,
        )
        .bind(code)
        .bind(description)
        .execute(&mut *conn)
        .await?;
    }

    sqlx::query(
        r#"
        INSERT INTO role_permissions (role_id, permission_id)
        SELECT $1, id FROM permissions
        ON CONFLICT (role_id, permission_id) DO NOTHING
        "#,
    )
    .bind(role_id)
    .execute(&mut *conn)
    .await?;

    Ok(())
}

pub async fn role_id_by_name(
    conn: &mut sqlx::PgConnection,
    name: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM roles WHERE name = $1")
        .bind(name)
        .fetch_optional(&mut *conn)
        .await
}

pub async fn permission_count(conn: &mut sqlx::PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM permissions")
        .fetch_one(&mut *conn)
        .await
}

pub async fn user_permissions(
    conn: &mut sqlx::PgConnection,
    user_id: uuid::Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        SELECT DISTINCT p.code
        FROM permissions p
        JOIN role_permissions rp ON rp.permission_id = p.id
        JOIN user_roles ur ON ur.role_id = rp.role_id
        JOIN users u ON u.id = ur.user_id
        WHERE ur.user_id = $1 AND u.is_active = true
        ORDER BY p.code
        "#,
    )
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await
}

pub async fn user_is_superadmin(
    conn: &mut sqlx::PgConnection,
    user_id: uuid::Uuid,
) -> Result<bool, sqlx::Error> {
    let count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM user_roles ur
        JOIN roles r ON r.id = ur.role_id
        JOIN users u ON u.id = ur.user_id
        WHERE ur.user_id = $1 AND r.name = 'superadmin' AND u.is_active = true
        "#,
    )
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(count > 0)
}

pub async fn list_roles(conn: &mut sqlx::PgConnection) -> Result<Vec<RoleRecord>, sqlx::Error> {
    sqlx::query_as::<_, RoleRecord>(
        r#"
        SELECT id, name, description, is_system, created_at, updated_at
        FROM roles
        ORDER BY is_system DESC, name
        "#,
    )
    .fetch_all(&mut *conn)
    .await
}

pub async fn find_role_by_id(
    conn: &mut sqlx::PgConnection,
    role_id: Uuid,
) -> Result<Option<RoleRecord>, sqlx::Error> {
    sqlx::query_as::<_, RoleRecord>(
        r#"
        SELECT id, name, description, is_system, created_at, updated_at
        FROM roles
        WHERE id = $1
        "#,
    )
    .bind(role_id)
    .fetch_optional(&mut *conn)
    .await
}

pub async fn insert_role(
    conn: &mut sqlx::PgConnection,
    name: &str,
    description: Option<&str>,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        INSERT INTO roles (name, description)
        VALUES ($1, $2)
        RETURNING id
        "#,
    )
    .bind(name)
    .bind(description)
    .fetch_one(&mut *conn)
    .await
}

pub async fn list_permissions(
    conn: &mut sqlx::PgConnection,
) -> Result<Vec<PermissionRecord>, sqlx::Error> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        r#"
        SELECT code, description
        FROM permissions
        ORDER BY code
        "#,
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(code, description)| PermissionRecord { code, description })
        .collect())
}

pub async fn role_permission_codes(
    conn: &mut sqlx::PgConnection,
    role_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        SELECT p.code
        FROM role_permissions rp
        JOIN permissions p ON p.id = rp.permission_id
        WHERE rp.role_id = $1
        ORDER BY p.code
        "#,
    )
    .bind(role_id)
    .fetch_all(&mut *conn)
    .await
}

pub async fn replace_role_permissions(
    conn: &mut sqlx::PgConnection,
    role_id: Uuid,
    codes: &[String],
) -> Result<(), sqlx::Error> {
    if !codes.is_empty() {
        let unique: Vec<String> = codes
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let found: i64 =
            sqlx::query_scalar("SELECT count(*) FROM permissions WHERE code = ANY($1)")
                .bind(&unique)
                .fetch_one(&mut *conn)
                .await?;
        if found != unique.len() as i64 {
            return Err(sqlx::Error::Protocol("unknown permission code".to_string()));
        }
    }
    sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
        .bind(role_id)
        .execute(&mut *conn)
        .await?;
    for code in codes {
        sqlx::query(
            r#"
            INSERT INTO role_permissions (role_id, permission_id)
            SELECT $1, id FROM permissions WHERE code = $2
            ON CONFLICT (role_id, permission_id) DO NOTHING
            "#,
        )
        .bind(role_id)
        .bind(code)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}
