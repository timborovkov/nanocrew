use laravel::db::Transaction;

/// What HTML artifacts remember.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("artifact_entries", |table| {
            table.id();
            table.foreign_id("page_id").constrained().cascade_on_delete();
            // Nobody, for what everyone in the space shares...
            table.foreign_id("user_id").nullable().constrained().cascade_on_delete();
            table.string("key");
            table.text("value");
            table.big_integer("version");
            table.timestamps();
            table.index("user_id");
        })
        .await?;

    // One index over both wouldn't do, because no two NULLs are the same...
    for statement in [
        "CREATE UNIQUE INDEX one_shared_entry ON artifact_entries (page_id, key) WHERE user_id IS NULL",
        "CREATE UNIQUE INDEX one_own_entry ON artifact_entries (page_id, user_id, key) WHERE user_id IS NOT NULL",
    ] {
        tx.query(statement).statement().await?;
    }

    Ok(())
}
