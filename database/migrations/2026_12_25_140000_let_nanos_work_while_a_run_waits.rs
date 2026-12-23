use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            table.big_integer("waits_in").nullable();
        })
        .await?;

    // Until now a waiting run kept everything else off its nano, so its step is the latest one...
    db::query!(
        "UPDATE runs SET waits_in = (
            SELECT MAX(messages.id) FROM agent_conversation_messages AS messages
            JOIN nanos ON nanos.conversation_id = messages.conversation_id
            WHERE nanos.id = runs.nano_id AND messages.role = 'assistant'
        )
        WHERE status = 'waiting' OR (status = 'queued' AND approved IS NOT NULL)"
    )
    .update()
    .await?;

    Ok(())
}
