use laravel::db::Transaction;

/// Until now every notification was about a nano.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("push_messages", |table| {
            table.foreign_id("nano_id").nullable().change();
        })
        .await
}
