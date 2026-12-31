use laravel::db::Transaction;

/// Which message outside the app shows a question with buttons, so they can go away once it's closed.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("question_messages", |table| {
            table.id();
            table.foreign_id("question_id").constrained().cascade_on_delete();
            // Another app gets a column of its own beside this one...
            table
                .foreign_id("telegram_account_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
            table.string("token").unique();
            // Not every app counts its messages...
            table.string("sent_as").nullable();
            table.boolean("settled").default(false);
            table.timestamps();
            table.index(["settled", "question_id"]);
        })
        .await?;

    tx.schema()
        .alter("telegram_outgoing", |table| {
            table
                .foreign_id("question_message_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
        })
        .await
}
