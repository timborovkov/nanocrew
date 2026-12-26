use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.string("effort").nullable();
        })
        .await?;

    tx.schema()
        .alter("nano_choices", |table| {
            table.string("effort").nullable();
        })
        .await
}
