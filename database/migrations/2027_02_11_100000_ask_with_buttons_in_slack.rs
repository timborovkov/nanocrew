use laravel::db::Transaction;

/// A question with options has buttons in Slack too.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("chat_apps", |table| {
            // Slack's app has to send presses, and one from before this doesn't...
            table.boolean("buttons").default(false);
        })
        .await?;

    tx.schema()
        .alter("question_messages", |table| {
            table
                .foreign_id("chat_account_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
            // Slack only takes buttons off a message by getting all of it again...
            table.text("text").nullable();
        })
        .await?;

    tx.schema()
        .alter("chat_outgoing", |table| {
            table
                .foreign_id("question_message_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
        })
        .await
}
