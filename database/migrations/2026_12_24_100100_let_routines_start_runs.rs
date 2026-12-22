use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            table.foreign_id("routine_id").nullable().constrained().null_on_delete();
            table.string("routine_name").nullable();
            table.text("webhook_body").nullable();
            table.timestamp("waiting_since").nullable();
            table.boolean("expired").default(false);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.index(["routine_id", "id"]);
        })
        .await
}
