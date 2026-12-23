use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("nanos", |table| {
            table.string("introduction").default("");
        })
        .await
}
