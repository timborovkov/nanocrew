use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table
                .foreign_id("backup_connection_id")
                .nullable()
                .references("model_connections")
                .null_on_delete();
            table.string("backup_model_name").nullable();
        })
        .await
}
