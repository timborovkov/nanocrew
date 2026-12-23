use laravel::db::Transaction;

/// A nano has a past in each chat it's in, and each is looked through on its own.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("DROP INDEX runs_in_chats").statement().await?;
    tx.query("CREATE INDEX runs_in_chats ON runs (nano_id, group_id, updated_at) WHERE trigger <> 'routine'")
        .statement()
        .await?;
    // The few that haven't ended, for a routine that asks who still works on it...
    tx.query("CREATE INDEX unfinished_runs ON runs (id) WHERE status IN ('queued', 'running', 'waiting')")
        .statement()
        .await?;

    Ok(())
}
