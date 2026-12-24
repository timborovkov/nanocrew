use laravel::db::Transaction;

/// Only Telegram waited for replies. Now a message can come from elsewhere too, so its link to an account
/// there is one of several, and may be empty.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("message_requests", |table| {
            table.id();
            table.foreign_id("run_id").unique().constrained().cascade_on_delete();
            table
                .foreign_id("telegram_account_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
            table.big_integer("sent_up_to").default(0);
            table.boolean("answered").default(false);
            table.timestamps();
        })
        .await?;

    tx.query(
        "INSERT INTO message_requests (id, run_id, telegram_account_id, sent_up_to, answered, created_at, updated_at)
        SELECT id, run_id, telegram_account_id, sent_up_to, answered, created_at, updated_at FROM telegram_requests",
    )
    .statement()
    .await?;

    tx.schema().drop("telegram_requests").await
}
