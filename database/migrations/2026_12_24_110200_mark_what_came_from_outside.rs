use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("memories", |table| {
            table.boolean("unchecked").default(false);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.boolean("outside").default(false);
        })
        .await
}
