use laravel::db::Transaction;

/// What a nano looks up before each run, so that it doesn't begin later the longer its chat is.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // For `history`, which counts what was said besides the work of routines and quiet runs...
    tx.query(
        "CREATE INDEX agent_messages_said ON agent_conversation_messages (conversation_id, id)
        WHERE json_extract(meta, '$.routine') IS NULL AND json_extract(meta, '$.quiet') IS NULL",
    )
    .statement()
    .await?;
    // For the newest summary of a chat...
    tx.query("CREATE INDEX runs_with_summaries ON runs (nano_id, summary_until) WHERE summary_until IS NOT NULL")
        .statement()
        .await?;

    Ok(())
}
