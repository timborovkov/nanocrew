use laravel::db::Transaction;

/// What every chat and every page asks about runs, so that neither takes longer the more a nano has done. Each has
/// the conditions of its one query, so nothing else gets its runs in another order because of these.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // For `runs::latest`...
    tx.query(
        "CREATE INDEX latest_runs ON runs (nano_id, group_id, subagent_id, updated_at)
        WHERE status <> 'steered' AND trigger NOT IN ('learning', 'work_report')",
    )
    .statement()
    .await?;
    // For `approval_queue::count`...
    tx.query("CREATE INDEX waiting_runs ON runs (user_id) WHERE status = 'waiting' AND waits_in IS NOT NULL")
        .statement()
        .await?;

    Ok(())
}
