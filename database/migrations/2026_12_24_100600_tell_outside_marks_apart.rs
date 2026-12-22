use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("routines", |table| {
            table.boolean("named_after_outside").default(false);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.boolean("repeats_outside").default(false);
        })
        .await
}
