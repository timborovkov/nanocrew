use laravel::db::Transaction;

/// `actions::begun` saves a step before its tools run, and the framework saves it again when they're done. That
/// goes into the row that's there already. Only the calls that began are ours to keep. Once anything came after
/// that row, the step was cut off, so it stays as it is.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TRIGGER finish_begun_step AFTER INSERT ON agent_conversation_messages
        WHEN NEW.role = 'assistant' AND (
            SELECT json_extract(meta, '$.begun') FROM agent_conversation_messages
            WHERE conversation_id = NEW.conversation_id AND id < NEW.id ORDER BY id DESC LIMIT 1
        )
        BEGIN
            UPDATE agent_conversation_messages SET
                status = NEW.status, content = NEW.content, payload = NEW.payload, usage = NEW.usage,
                meta = json_set(COALESCE(NEW.meta, '{}'), '$.started', json_extract(meta, '$.started'))
            WHERE id = (
                SELECT MAX(id) FROM agent_conversation_messages
                WHERE conversation_id = NEW.conversation_id AND id < NEW.id
            );
            DELETE FROM agent_conversation_messages WHERE id = NEW.id;
        END",
    )
    .statement()
    .await?;

    Ok(())
}
