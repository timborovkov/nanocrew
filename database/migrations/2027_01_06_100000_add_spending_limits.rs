use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // In dollars for each month...
    tx.schema()
        .alter("users", |table| {
            table.double("spending_limit").nullable();
            table.timestamp("limit_told_at").nullable();
            table.timestamp("nanos_paused_at").nullable();
        })
        .await?;

    tx.schema()
        .alter("nano_choices", |table| {
            table.double("spending_limit").nullable();
            table.timestamp("limit_told_at").nullable();
        })
        .await
}
