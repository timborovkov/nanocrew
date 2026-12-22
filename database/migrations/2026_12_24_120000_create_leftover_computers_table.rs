use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("leftover_computers", |table| {
            table.id();
            table.string("sandbox").unique();
            table.timestamps();
        })
        .await
}
