use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for table in ["runs", "queued_messages"] {
        tx.schema()
            .alter(table, |table| {
                table.text("reply_part").nullable();
            })
            .await?;
    }

    Ok(())
}
