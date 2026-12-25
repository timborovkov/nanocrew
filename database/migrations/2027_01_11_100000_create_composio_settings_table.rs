use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // One row at most, for the whole install. Without it, nothing ever goes to Composio...
    tx.schema()
        .create("composio_settings", |table| {
            table.id();
            table.text("encrypted_key");
            table.boolean("shared");
            table.timestamps();
        })
        .await
}
