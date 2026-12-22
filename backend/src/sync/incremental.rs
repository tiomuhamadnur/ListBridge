use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::graph::{AuthError, AuthErrorKind, GraphConnector, GraphListItem, PagedResult};
use crate::repositories::audit;
use crate::repositories::sync as sync_repo;
use crate::schema::MetadataContext;

use super::full::{
    self, FullSyncOptions, FullSyncStats, RunFinish, SyncError, apply_batch, create_run,
    ensure_schema_current, finish_run, load_target_mapping, qualified_table_or_err,
    quote_ident_or_err, update_progress,
};

pub const MAX_DELTA_RETRIES: usize = 2;
const MAX_RETRY_DELAY_SECONDS: u64 = 2;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct IncrementalSyncOptions {
    #[serde(flatten)]
    pub page: FullSyncOptions,
    #[serde(default)]
    pub allow_reconciliation: Option<bool>,
}

impl IncrementalSyncOptions {
    fn bounded(&self) -> (u32, usize) {
        self.page.bounded()
    }

    fn allow_reconciliation(&self) -> bool {
        self.allow_reconciliation.unwrap_or(true)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct IncrementalSyncResult {
    pub run_id: Uuid,
    pub status: &'static str,
    pub connection_id: Uuid,
    pub run_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<&'static str>,
    #[serde(flatten)]
    pub stats: FullSyncStats,
}

impl IncrementalSyncResult {
    fn new(run_id: Uuid, connection_id: Uuid, finish: &RunFinish, stats: FullSyncStats) -> Self {
        Self {
            run_id,
            status: "success",
            connection_id,
            run_type: finish.run_type,
            fallback_reason: finish.fallback_reason,
            stats,
        }
    }
}

#[derive(Debug)]
enum DeltaFetchError {
    Unsupported(SyncError),
    InvalidCursor(SyncError),
    Other(SyncError),
}

impl DeltaFetchError {
    fn into_sync(self) -> SyncError {
        match self {
            Self::Unsupported(err) | Self::InvalidCursor(err) | Self::Other(err) => err,
        }
    }
}

#[derive(Debug, Clone)]
struct ExistingState {
    delta_link: Option<String>,
    delta_supported: Option<bool>,
}

pub(super) fn is_delta_unsupported(err: &AuthError) -> bool {
    if err.is_actionable_block() {
        return false;
    }
    let code = err.code.as_deref().unwrap_or("").to_ascii_lowercase();
    err.kind == AuthErrorKind::Unsupported
        || err.status == Some(404)
        || (err.status == Some(400)
            && (code.contains("notsupported")
                || code.contains("unsupported")
                || code.contains("deltanotsupported")))
}

pub(super) fn is_invalid_delta_cursor(err: &AuthError) -> bool {
    if err.is_actionable_block() {
        return false;
    }
    let code = err.code.as_deref().unwrap_or("").to_ascii_lowercase();
    err.status == Some(410)
        || code.contains("syncstatenotfound")
        || code.contains("resync")
        || code.contains("gone")
        || (err.status == Some(400)
            && (code.contains("invalidrequest") || code.contains("expired")))
}

fn graph_error(err: &AuthError) -> SyncError {
    let (code, message, status) = crate::connections::graph_error_sync(err);
    SyncError {
        code,
        message,
        status,
    }
}

async fn load_existing_state(
    pool: &PgPool,
    connection_id: Uuid,
) -> Result<ExistingState, SyncError> {
    #[derive(sqlx::FromRow)]
    struct StateRow {
        delta_link: Option<String>,
        last_cursor: Option<String>,
        delta_supported: Option<bool>,
    }
    let mut conn = pool.acquire().await?;
    sync_repo::ensure_state(&mut conn, connection_id).await?;
    let row = sqlx::query_as::<_, StateRow>(
        "SELECT delta_link, last_cursor, delta_supported FROM sync_states WHERE connection_id = $1",
    )
    .bind(connection_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(ExistingState {
        delta_link: row.delta_link.or(row.last_cursor),
        delta_supported: row.delta_supported,
    })
}

async fn get_delta_page(
    client: &dyn GraphConnector,
    site_id: &str,
    list_id: &str,
    cursor: Option<&str>,
    top: u32,
    stats: &mut FullSyncStats,
) -> Result<PagedResult<GraphListItem>, DeltaFetchError> {
    loop {
        match client.list_items_delta(site_id, list_id, cursor, top).await {
            Ok(page) => return Ok(page),
            Err(err)
                if err.kind == AuthErrorKind::Throttling
                    && stats.retry_count < MAX_DELTA_RETRIES =>
            {
                stats.throttling_count += 1;
                stats.retry_count += 1;
                let delay = err
                    .retry_after_seconds
                    .unwrap_or(1)
                    .min(MAX_RETRY_DELAY_SECONDS);
                tokio::time::sleep(Duration::from_secs(delay)).await;
            }
            Err(err) => {
                let sync_err = graph_error(&err);
                return Err(if cursor.is_none() && is_delta_unsupported(&err) {
                    DeltaFetchError::Unsupported(sync_err)
                } else if cursor.is_some() && is_invalid_delta_cursor(&err) {
                    DeltaFetchError::InvalidCursor(sync_err)
                } else {
                    DeltaFetchError::Other(sync_err)
                });
            }
        }
    }
}

async fn get_full_page(
    client: &dyn GraphConnector,
    site_id: &str,
    list_id: &str,
    next_link: Option<&str>,
    top: u32,
) -> Result<PagedResult<GraphListItem>, SyncError> {
    client
        .list_items_page(site_id, list_id, next_link, top)
        .await
        .map_err(|err| graph_error(&err))
}

async fn start_run(
    pool: &PgPool,
    connection_id: Uuid,
    actor_user_id: Uuid,
    version: i32,
    run_type: &'static str,
) -> Result<Uuid, SyncError> {
    let run_id = create_run(pool, connection_id, version, run_type, None).await?;
    let mut conn = pool.acquire().await?;
    audit::append(
        &mut conn,
        Some(actor_user_id),
        "sync.run_started",
        Some("sharepoint_connection"),
        Some(&connection_id.to_string()),
        Some(&json!({
            "run_id": run_id,
            "trigger": "manual",
            "run_type": run_type,
            "schema_version": version,
        })),
    )
    .await?;
    Ok(run_id)
}

async fn apply_tombstones(
    pool: &PgPool,
    mapping: &super::full::TargetMapping,
    ids: &[String],
) -> Result<usize, SyncError> {
    if ids.is_empty() {
        return Ok(0);
    }
    let mut tx = pool.begin().await?;
    let table = qualified_table_or_err(&mapping.schema, &mapping.table)?;
    let is_deleted = quote_ident_or_err("is_deleted")?;
    let synced_at = quote_ident_or_err("synced_at")?;
    let id_col = quote_ident_or_err("sharepoint_item_id")?;
    let sql = format!(
        "UPDATE {table} SET {is_deleted} = true, {synced_at} = now() \
         WHERE {is_deleted} = false AND {id_col} = ANY($1)"
    );
    let affected = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(ids.to_vec())
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;
    Ok(affected as usize)
}

async fn apply_delta_chunk(
    pool: &PgPool,
    mapping: &super::full::TargetMapping,
    items: &[GraphListItem],
    stats: &mut FullSyncStats,
    run_id: Uuid,
) -> Result<(), SyncError> {
    let mut deduped: BTreeMap<String, GraphListItem> = BTreeMap::new();
    let mut removed: BTreeSet<String> = BTreeSet::new();
    for item in items {
        if item.removed {
            removed.insert(item.id.clone());
        } else {
            deduped.insert(item.id.clone(), item.clone());
        }
    }
    for id in &removed {
        deduped.remove(id);
    }
    let active: Vec<GraphListItem> = deduped.into_values().collect();
    let removed: Vec<String> = removed.into_iter().collect();

    if !active.is_empty() {
        let (inserted, updated) = apply_batch(pool, mapping, &active).await?;
        stats.items_inserted += inserted;
        stats.items_updated += updated;
        stats.batches_applied += 1;
    }
    if !removed.is_empty() {
        let deleted = apply_tombstones(pool, mapping, &removed).await?;
        stats.items_deleted += deleted;
        stats.batches_applied += 1;
    }
    if !active.is_empty() || !removed.is_empty() {
        let mut conn = pool.acquire().await?;
        update_progress(&mut conn, run_id, stats).await?;
    }
    Ok(())
}

async fn delete_missing_after_reconciliation(
    pool: &PgPool,
    mapping: &super::full::TargetMapping,
    expected_ids: &BTreeSet<String>,
) -> Result<usize, SyncError> {
    let mut tx = pool.begin().await?;
    let table = qualified_table_or_err(&mapping.schema, &mapping.table)?;
    let is_deleted = quote_ident_or_err("is_deleted")?;
    let synced_at = quote_ident_or_err("synced_at")?;
    let id_col = quote_ident_or_err("sharepoint_item_id")?;
    let sql = format!(
        "UPDATE {table} SET {is_deleted} = true, {synced_at} = now() \
         WHERE {is_deleted} = false AND NOT ({id_col} = ANY($1))"
    );
    let affected = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(expected_ids.iter().cloned().collect::<Vec<_>>())
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;
    Ok(affected as usize)
}

async fn probe_delta_baseline(
    client: &dyn GraphConnector,
    context: &MetadataContext,
    page_size: u32,
    stats: &mut FullSyncStats,
) -> Result<Option<String>, SyncError> {
    match get_delta_page(
        client,
        &context.site.id,
        &context.list.id,
        None,
        page_size,
        stats,
    )
    .await
    {
        Ok(page) => Ok(page.delta_link),
        Err(DeltaFetchError::Unsupported(_)) => Ok(None),
        Err(err) => Err(err.into_sync()),
    }
}

#[allow(clippy::too_many_arguments)]
async fn stream_delta_pages(
    pool: &PgPool,
    connection_id: Uuid,
    context: &MetadataContext,
    client: &dyn GraphConnector,
    options: &IncrementalSyncOptions,
    run_id: Uuid,
    stats: &mut FullSyncStats,
    initial_cursor: Option<&str>,
) -> Result<Option<String>, (DeltaFetchError, bool)> {
    let mapping = load_target_mapping(pool, connection_id)
        .await
        .map_err(|err| (DeltaFetchError::Other(err), false))?;
    let (page_size, batch_size) = options.bounded();
    let mut cursor = initial_cursor.map(ToOwned::to_owned);
    let mut page_index = 0;

    loop {
        let page = get_delta_page(
            client,
            &context.site.id,
            &context.list.id,
            cursor.as_deref(),
            page_size,
            stats,
        )
        .await
        .map_err(|err| (err, page_index == 0))?;
        page_index += 1;
        stats.pages_read += 1;
        stats.items_read += page.items.len();
        stats.items_skipped += page.items.iter().filter(|i| i.removed).count();
        for chunk in page.items.chunks(batch_size) {
            apply_delta_chunk(pool, &mapping, chunk, stats, run_id)
                .await
                .map_err(|err| (DeltaFetchError::Other(err), false))?;
        }
        match page.next_link {
            Some(link) if page_index < full::MAX_PAGES => cursor = Some(link),
            Some(_) => {
                let message = format!("delta sync exceeded page limit of {}", full::MAX_PAGES);
                return Err((
                    DeltaFetchError::Other(SyncError::conflict(
                        "sync_page_limit_exceeded",
                        message,
                    )),
                    false,
                ));
            }
            None => return Ok(page.delta_link),
        }
    }
}

async fn fail_run(
    pool: &PgPool,
    connection_id: Uuid,
    run_id: Uuid,
    actor_user_id: Uuid,
    stats: &FullSyncStats,
    err: &SyncError,
    finish: &RunFinish,
) -> Result<(), SyncError> {
    finish_run(
        pool,
        connection_id,
        run_id,
        actor_user_id,
        stats,
        Some((err.code, &err.message)),
        finish,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn reconcile_core(
    pool: &PgPool,
    connection_id: Uuid,
    actor_user_id: Uuid,
    context: &MetadataContext,
    client: &dyn GraphConnector,
    options: &IncrementalSyncOptions,
    run_id: Uuid,
    stats: &mut FullSyncStats,
    finish: &mut RunFinish,
) -> Result<(), SyncError> {
    let mapping = load_target_mapping(pool, connection_id).await?;
    let (page_size, batch_size) = options.bounded();
    let mut expected_ids: BTreeSet<String> = BTreeSet::new();
    let mut next_link: Option<String> = None;
    let mut page_index = 0;

    loop {
        let page = match get_full_page(
            client,
            &context.site.id,
            &context.list.id,
            next_link.as_deref(),
            page_size,
        )
        .await
        {
            Ok(page) => page,
            Err(err) => {
                fail_run(
                    pool,
                    connection_id,
                    run_id,
                    actor_user_id,
                    stats,
                    &err,
                    finish,
                )
                .await?;
                return Err(err);
            }
        };
        page_index += 1;
        stats.pages_read += 1;
        stats.items_read += page.items.len();
        stats.items_skipped += page.items.iter().filter(|i| i.removed).count();
        for item in &page.items {
            if !item.removed {
                expected_ids.insert(item.id.clone());
            }
        }
        for chunk in page.items.chunks(batch_size) {
            if let Err(err) = apply_delta_chunk(pool, &mapping, chunk, stats, run_id).await {
                fail_run(
                    pool,
                    connection_id,
                    run_id,
                    actor_user_id,
                    stats,
                    &err,
                    finish,
                )
                .await?;
                return Err(err);
            }
        }
        match page.next_link {
            Some(link) if page_index < full::MAX_PAGES => next_link = Some(link),
            Some(_) => {
                let message = format!("reconciliation exceeded page limit of {}", full::MAX_PAGES);
                let err = SyncError::conflict("sync_page_limit_exceeded", message);
                fail_run(
                    pool,
                    connection_id,
                    run_id,
                    actor_user_id,
                    stats,
                    &err,
                    finish,
                )
                .await?;
                return Err(err);
            }
            None => break,
        }
    }

    let deleted = match delete_missing_after_reconciliation(pool, &mapping, &expected_ids).await {
        Ok(deleted) => deleted,
        Err(err) => {
            fail_run(
                pool,
                connection_id,
                run_id,
                actor_user_id,
                stats,
                &err,
                finish,
            )
            .await?;
            return Err(err);
        }
    };
    stats.items_deleted += deleted;
    let mut conn = pool.acquire().await?;
    update_progress(&mut conn, run_id, stats).await?;
    drop(conn);

    match probe_delta_baseline(client, context, page_size, stats).await {
        Ok(Some(link)) => {
            finish.delta_link = Some(link);
            finish.delta_supported = Some(true);
        }
        Ok(None) => {
            finish.delta_link = None;
            finish.delta_supported = Some(false);
        }
        Err(err) => {
            tracing::warn!(error = %err.message, "delta baseline probe failed after reconciliation");
        }
    }

    finish_run(
        pool,
        connection_id,
        run_id,
        actor_user_id,
        stats,
        None,
        finish,
    )
    .await?;
    Ok(())
}

pub(super) async fn run_incremental(
    pool: &PgPool,
    connection_id: Uuid,
    actor_user_id: Uuid,
    context: &MetadataContext,
    client: &dyn GraphConnector,
    options: IncrementalSyncOptions,
) -> Result<IncrementalSyncResult, SyncError> {
    let mapping = load_target_mapping(pool, connection_id).await?;
    ensure_schema_current(pool, connection_id, context, &mapping).await?;
    let state = load_existing_state(pool, connection_id).await?;

    let mut finish = RunFinish {
        run_type: "delta",
        stage: "delta_sync",
        delta_link: None,
        delta_supported: state.delta_supported,
        reset_cursor: false,
        fallback_reason: None,
    };
    let run_id = start_run(pool, connection_id, actor_user_id, mapping.version, "delta").await?;
    let mut stats = FullSyncStats::default();

    if state.delta_supported == Some(false) {
        finish.run_type = "reconciliation";
        finish.stage = "reconciliation";
        finish.fallback_reason = Some("delta_unsupported");
        reconcile_core(
            pool,
            connection_id,
            actor_user_id,
            context,
            client,
            &options,
            run_id,
            &mut stats,
            &mut finish,
        )
        .await?;
        return Ok(IncrementalSyncResult::new(
            run_id,
            connection_id,
            &finish,
            stats,
        ));
    }

    match stream_delta_pages(
        pool,
        connection_id,
        context,
        client,
        &options,
        run_id,
        &mut stats,
        state.delta_link.as_deref(),
    )
    .await
    {
        Ok(Some(delta_link)) => {
            finish.delta_link = Some(delta_link);
            finish.delta_supported = Some(true);
            finish_run(
                pool,
                connection_id,
                run_id,
                actor_user_id,
                &stats,
                None,
                &finish,
            )
            .await?;
            Ok(IncrementalSyncResult::new(
                run_id,
                connection_id,
                &finish,
                stats,
            ))
        }
        Ok(None) => {
            let message = "Microsoft Graph delta response did not include a deltaLink; cursor was not advanced";
            let err = SyncError::conflict("delta_link_missing", message);
            fail_run(
                pool,
                connection_id,
                run_id,
                actor_user_id,
                &stats,
                &err,
                &finish,
            )
            .await?;
            Err(err)
        }
        Err((first_error, is_first_page)) => {
            if options.allow_reconciliation() && is_first_page {
                match &first_error {
                    DeltaFetchError::InvalidCursor(_) => {
                        finish.run_type = "reconciliation";
                        finish.stage = "reconciliation";
                        finish.fallback_reason = Some("invalid_delta_cursor");
                        reconcile_core(
                            pool,
                            connection_id,
                            actor_user_id,
                            context,
                            client,
                            &options,
                            run_id,
                            &mut stats,
                            &mut finish,
                        )
                        .await?;
                        return Ok(IncrementalSyncResult::new(
                            run_id,
                            connection_id,
                            &finish,
                            stats,
                        ));
                    }
                    DeltaFetchError::Unsupported(_) => {
                        finish.run_type = "reconciliation";
                        finish.stage = "reconciliation";
                        finish.fallback_reason = Some("delta_unsupported");
                        finish.delta_supported = Some(false);
                        reconcile_core(
                            pool,
                            connection_id,
                            actor_user_id,
                            context,
                            client,
                            &options,
                            run_id,
                            &mut stats,
                            &mut finish,
                        )
                        .await?;
                        return Ok(IncrementalSyncResult::new(
                            run_id,
                            connection_id,
                            &finish,
                            stats,
                        ));
                    }
                    DeltaFetchError::Other(_) => {}
                }
            }
            let err = first_error.into_sync();
            fail_run(
                pool,
                connection_id,
                run_id,
                actor_user_id,
                &stats,
                &err,
                &finish,
            )
            .await?;
            Err(err)
        }
    }
}

pub(super) async fn run_reconciliation(
    pool: &PgPool,
    connection_id: Uuid,
    actor_user_id: Uuid,
    context: &MetadataContext,
    client: &dyn GraphConnector,
    options: IncrementalSyncOptions,
) -> Result<IncrementalSyncResult, SyncError> {
    let mapping = load_target_mapping(pool, connection_id).await?;
    ensure_schema_current(pool, connection_id, context, &mapping).await?;
    let state = load_existing_state(pool, connection_id).await?;
    let mut finish = RunFinish {
        run_type: "reconciliation",
        stage: "reconciliation",
        delta_link: None,
        delta_supported: state.delta_supported,
        reset_cursor: false,
        fallback_reason: None,
    };
    let run_id = start_run(
        pool,
        connection_id,
        actor_user_id,
        mapping.version,
        finish.run_type,
    )
    .await?;
    let mut stats = FullSyncStats::default();
    reconcile_core(
        pool,
        connection_id,
        actor_user_id,
        context,
        client,
        &options,
        run_id,
        &mut stats,
        &mut finish,
    )
    .await?;
    Ok(IncrementalSyncResult::new(
        run_id,
        connection_id,
        &finish,
        stats,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_delta_capability_and_invalid_cursor() {
        let unsupported = AuthError::new(AuthErrorKind::InvalidResponse, "not supported")
            .with_status(404)
            .with_code("notSupported");
        assert!(is_delta_unsupported(&unsupported));
        assert!(!is_invalid_delta_cursor(&unsupported));

        let expired = AuthError::new(AuthErrorKind::InvalidResponse, "gone")
            .with_status(410)
            .with_code("syncStateNotFound");
        assert!(is_invalid_delta_cursor(&expired));
        assert!(!is_delta_unsupported(&expired));

        let blocked = AuthError::new(AuthErrorKind::PermissionDenied, "denied").with_status(403);
        assert!(!is_delta_unsupported(&blocked));
        assert!(!is_invalid_delta_cursor(&blocked));
    }

    #[test]
    fn reconciliation_options_default_to_enabled() {
        let options = IncrementalSyncOptions::default();
        assert!(options.allow_reconciliation());
        assert!(
            !IncrementalSyncOptions {
                allow_reconciliation: Some(false),
                ..Default::default()
            }
            .allow_reconciliation()
        );
    }
}
