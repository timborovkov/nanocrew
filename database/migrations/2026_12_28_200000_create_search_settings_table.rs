use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // One row at most, for the whole install. Without it, searches go to the free default...
    tx.schema()
        .create("search_settings", |table| {
            table.id();
            table.string("service");
            table.text("address").nullable();
            table.timestamps();
        })
        .await
}
