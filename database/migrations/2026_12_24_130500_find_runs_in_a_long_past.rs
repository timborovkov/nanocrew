use laravel::db::Transaction;

/// Indexes for what is asked about every step of a run, so that it never reads a nano's whole past.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            table.index(["nano_id", "id"]);
        })
        .await?;
    // The latest runs of each routine, also of those that are gone and only left a name...
    tx.query(
        "CREATE INDEX runs_of_routines ON runs (nano_id, COALESCE(routine_id, routine_name), id)
        WHERE trigger = 'routine'",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX runs_in_chats ON runs (nano_id, updated_at) WHERE trigger <> 'routine'")
        .statement()
        .await?;

    Ok(())
}
