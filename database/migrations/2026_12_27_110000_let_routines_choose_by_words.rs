use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("routines", |table| {
            table.json("only_when").default("[]");
            table.boolean("words_after_outside").default(false);
        })
        .await?;

    tx.schema()
        .create("skipped_events", |table| {
            table.id();
            table.foreign_id("routine_id").constrained().cascade_on_delete();
            table.string("reason");
            table.timestamp("created_at");
            table.index(["routine_id", "id"]);
        })
        .await
}
