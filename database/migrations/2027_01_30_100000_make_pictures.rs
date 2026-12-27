use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // The model stays when its connection goes, so they hear that it's gone...
    tx.schema()
        .alter("users", |table| {
            table
                .foreign_id("picture_connection_id")
                .nullable()
                .references("model_connections")
                .null_on_delete();
            table.string("picture_model_name").nullable();
        })
        .await?;

    // Counted before each one, like searches that cost money...
    tx.schema()
        .alter("runs", |table| {
            table.integer("paid_pictures").default(0);
        })
        .await
}
