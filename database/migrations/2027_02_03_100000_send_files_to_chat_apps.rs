use laravel::db::Transaction;

/// A file a nano gave someone goes to the chat app they wrote from.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for outgoing in ["telegram_outgoing", "chat_outgoing"] {
        tx.schema()
            .alter(outgoing, |table| {
                table
                    .foreign_id("shared_file_id")
                    .nullable()
                    .constrained()
                    .null_on_delete();
            })
            .await?;
    }

    Ok(())
}
