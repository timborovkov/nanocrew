use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("nanos", |table| {
            table.string("notify").default("everything");
        })
        .await?;
    tx.schema()
        .alter("routines", |table| {
            table.boolean("to_telegram").default(false);
        })
        .await?;
    tx.schema()
        .alter("users", |table| {
            table.boolean("private_notifications").default(true);
        })
        .await?;

    // Someone else wrote the message, and the owner only passed it on...
    tx.schema()
        .alter("runs", |table| {
            table.boolean("forwarded").default(false);
        })
        .await
}
