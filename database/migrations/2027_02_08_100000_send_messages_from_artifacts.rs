use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            // The artifact that wrote its message...
            table.foreign_id("page_id").nullable().constrained().null_on_delete();
        })
        .await
}
