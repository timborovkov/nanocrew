use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // One row, made the first time someone wants notifications...
    tx.schema()
        .create("push_keys", |table| {
            table.id();
            table.text("encrypted_private_key");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("push_subscriptions", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("endpoint").length(2048).unique();
            table.string("public_key");
            table.text("encrypted_auth");
            table.string("device");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("push_messages", |table| {
            table.id();
            table.foreign_id("push_subscription_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.text("payload");
            table.integer("attempts").default(0);
            table.timestamp("not_before").nullable();
            table.timestamps();
        })
        .await
}
