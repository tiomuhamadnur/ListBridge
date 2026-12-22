use secrecy::SecretString;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::repositories::{audit, rbac, users};
use crate::security::{hash_password, validate_password};

pub struct BootstrapResult {
    pub user_id: Uuid,
    pub permission_count: i64,
}

pub async fn superadmin(
    conn: &mut PgConnection,
    email: &str,
    password: &SecretString,
) -> Result<BootstrapResult, String> {
    validate_password(password)?;

    let email = email.trim().to_ascii_lowercase();
    if email.len() < 5 || !email.contains('@') || email.starts_with('@') || email.ends_with('@') {
        return Err("invalid bootstrap email".to_string());
    }

    rbac::ensure_system_rbac(conn)
        .await
        .map_err(|_| "failed to initialize system RBAC".to_string())?;
    let role_id = rbac::role_id_by_name(conn, "superadmin")
        .await
        .map_err(|_| "failed to resolve superadmin role".to_string())?
        .ok_or_else(|| "superadmin role is missing".to_string())?;

    let password_hash = hash_password(password)?;
    let user_id = users::insert_user(conn, &email, &password_hash)
        .await
        .map_err(|_| "failed to create bootstrap user".to_string())?;
    users::assign_role(conn, user_id, role_id)
        .await
        .map_err(|_| "failed to assign superadmin role".to_string())?;
    let permission_count = rbac::permission_count(conn)
        .await
        .map_err(|_| "failed to count permissions".to_string())?;

    audit::append(
        conn,
        Some(user_id),
        "bootstrap.superadmin_created",
        Some("user"),
        Some(&user_id.to_string()),
        None,
    )
    .await
    .map_err(|_| "failed to write bootstrap audit".to_string())?;

    Ok(BootstrapResult {
        user_id,
        permission_count,
    })
}
