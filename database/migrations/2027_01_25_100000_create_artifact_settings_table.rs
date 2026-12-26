use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // One row at most, for the whole install...
    tx.schema()
        .create("artifact_settings", |table| {
            table.id();
            table.boolean("loads_libraries");
            table.timestamps();
        })
        .await
}
