use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // With all that `spending::spent` adds up, so it needn't look at each record...
    tx.schema()
        .alter("usage_records", |table| {
            table.index(["user_id", "created_at", "provider", "nano_id", "cost"]);
            table.drop_index(["user_id", "created_at"]);
        })
        .await?;

    // What a query asks has to be the same to the letter as here, as in `deliveries::with_images`...
    tx.query(
        r#"CREATE INDEX agent_messages_with_images ON agent_conversation_messages (conversation_id, id)
        WHERE role = 'user' AND payload LIKE '%"type":"attachment"%'"#,
    )
    .statement()
    .await?;

    Ok(())
}
