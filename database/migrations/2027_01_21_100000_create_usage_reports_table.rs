use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // One row at most, for the whole install. Without it nobody was told yet, and nothing goes out...
    tx.schema()
        .create("usage_reports", |table| {
            table.id();
            table.text("install");
            table.timestamp("told_at");
            table.timestamp("dismissed_at").nullable();
            table.date("reported_day").nullable();
            table.timestamps();
        })
        .await
}
