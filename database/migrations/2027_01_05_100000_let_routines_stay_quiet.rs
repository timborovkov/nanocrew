use laravel::db::Transaction;

/// A run that had nothing to report. It's left out of the chat and of what its nano sees, so many of them
/// never hide one that had something to say.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            table.boolean("quiet").default(false);
        })
        .await?;

    // A routine that looks every few minutes can have a great many of these in a row...
    tx.query(
        "CREATE INDEX runs_with_news ON runs (nano_id, COALESCE(routine_id, routine_name), id)
        WHERE trigger = 'routine' AND quiet = 0",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX agent_messages_with_news ON agent_conversation_messages (conversation_id, id)
        WHERE json_extract(meta, '$.quiet') IS NULL",
    )
    .statement()
    .await?;

    Ok(())
}
