use laravel::db::Transaction;

/// Someone can write to their nano in a group of a chat app, and the answer goes there.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("message_requests", |table| {
            table.string("reply_to").nullable();
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.boolean("among_others").default(false);
            table.text("quoted").nullable();
        })
        .await
}
