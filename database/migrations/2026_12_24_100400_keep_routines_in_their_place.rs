use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("routines", |table| {
            table.boolean("written_by_nano").default(false);
            table.boolean("written_after_outside").default(false);
            table.boolean("planned_by_run").default(false);
            table.integer("webhook_version").default(0);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.integer("webhook_bytes").nullable();
            table.boolean("webhook_cut").default(false);
            table.boolean("written_by_nano").default(false);
            table.boolean("written_after_outside").default(false);
        })
        .await?;

    // A chat reads its owner's messages and its routines' apart, so many of one never hide the other...
    tx.query(
        "CREATE INDEX agent_messages_without_routine ON agent_conversation_messages (conversation_id, id)
        WHERE json_extract(meta, '$.routine') IS NULL",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX agent_messages_run ON agent_conversation_messages
        (conversation_id, json_extract(meta, '$.run_id'))",
    )
    .statement()
    .await?;

    Ok(())
}
