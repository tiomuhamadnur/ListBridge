use std::error::Error;
use std::sync::Arc;

use listbridge::bootstrap;
use listbridge::config::Config;
use listbridge::db;
use listbridge::repositories::rbac;
use listbridge::security;
use listbridge::{health, telemetry};
use sqlx::Acquire;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    let role = args.get(1).map(String::as_str).unwrap_or("web");
    let config = Config::from_env()?;
    telemetry::init(&config.log_level, role);

    match role {
        "web" => run_web(&config).await?,
        "worker" => run_worker(&config).await?,
        "migrate" => run_migrate(&config).await?,
        "bootstrap" => run_bootstrap(&config, &args[2..]).await?,
        other => return Err(format!("unknown role: {other}").into()),
    }

    Ok(())
}

async fn migrate_and_seed(pool: &sqlx::PgPool) -> Result<(), Box<dyn Error>> {
    db::migrate(pool).await?;
    let mut conn = pool.acquire().await?;
    rbac::ensure_system_rbac(&mut conn).await?;
    Ok(())
}

async fn run_web(config: &Config) -> Result<(), Box<dyn Error>> {
    let pool = db::connect(&config.database_url).await?;
    migrate_and_seed(&pool).await?;
    telemetry::start_db_writer(pool.clone());
    let encryption_key = Arc::new(security::load_encryption_key(config)?);

    let app = health::routes(
        pool,
        config.static_dir.clone(),
        config.session_ttl_hours,
        config.cookie_secure,
        config.cors_allowed_origins.clone(),
        encryption_key,
        config.graph_tenant_id.clone(),
        config.graph_client_id.clone(),
        config.graph_authority.clone(),
    );
    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;

    tracing::info!(addr = %config.bind_addr, "web/API listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn run_worker(config: &Config) -> Result<(), Box<dyn Error>> {
    let pool = db::connect(&config.database_url).await?;
    migrate_and_seed(&pool).await?;
    telemetry::start_db_writer(pool.clone());
    let encryption_key = Arc::new(security::load_encryption_key(config)?);
    let state = listbridge::sync::queue::worker_state(pool.clone(), config, encryption_key);
    let worker_id = format!("worker-{}", uuid::Uuid::new_v4());
    tracing::info!(worker_id = %worker_id, "sync worker started");
    listbridge::sync::queue::run_worker_loop(pool, state, worker_id, shutdown_signal()).await;
    Ok(())
}

async fn run_migrate(config: &Config) -> Result<(), Box<dyn Error>> {
    let pool = db::connect(&config.database_url).await?;
    migrate_and_seed(&pool).await?;
    tracing::info!("migrations applied");
    Ok(())
}

fn parse_bootstrap_args(args: &[String]) -> Result<(&str, &str), String> {
    let mut email = None;
    let mut password_file = None;
    let mut iter = args.iter();

    while let Some(argument) = iter.next() {
        match argument.as_str() {
            "--email" => email = iter.next().map(String::as_str),
            "--password-file" => password_file = iter.next().map(String::as_str),
            other => return Err(format!("unknown bootstrap option: {other}")),
        }
    }

    let email = email.ok_or_else(|| "--email is required".to_string())?;
    let password_file = password_file.ok_or_else(|| "--password-file is required".to_string())?;
    Ok((email, password_file))
}

async fn run_bootstrap(config: &Config, args: &[String]) -> Result<(), Box<dyn Error>> {
    let (email, password_file) = parse_bootstrap_args(args)?;
    let password = security::read_secret_file(password_file)?;

    let pool = db::connect(&config.database_url).await?;
    db::migrate(&pool).await?;

    let mut connection = pool.acquire().await?;
    let mut transaction = connection.begin().await?;
    let result = bootstrap::superadmin(&mut transaction, email, &password).await?;
    transaction.commit().await?;

    tracing::info!(
        user_id = %result.user_id,
        permissions = result.permission_count,
        "superadmin bootstrap completed"
    );
    Ok(())
}

async fn shutdown_signal() {
    match tokio::signal::ctrl_c().await {
        Ok(()) => tracing::info!("shutdown signal received"),
        Err(error) => tracing::error!(error = %error, "failed to install shutdown signal"),
    }
}
