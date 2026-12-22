use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("webhook_deliveries", |table| {
            table.id();
            table.foreign_id("routine_id").constrained().cascade_on_delete();
            table.string("delivery_id");
            table.timestamp("created_at");
            table.unique(["routine_id", "delivery_id"]);
        })
        .await
}
