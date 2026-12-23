use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("search_settings", |table| {
            table.text("encrypted_key").nullable();
            table.boolean("shared").default(false);
        })
        .await?;

    // Counted before each one, so neither a restart nor a pause gives a request more of them...
    tx.schema()
        .alter("runs", |table| {
            table.integer("paid_lookups").default(0);
        })
        .await
}
