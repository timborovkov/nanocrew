use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for table in ["users", "nanos"] {
        tx.schema()
            .alter(table, |table| {
                table
                    .foreign_id("model_connection_id")
                    .nullable()
                    .constrained()
                    .null_on_delete();
                table.string("model_name").nullable();
            })
            .await?;
    }

    Ok(())
}
