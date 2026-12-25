use laravel::db::Transaction;

/// For Slack and other apps like it. Each has one row that says how to reach it, and the rest says which.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chat_apps", |table| {
            table.id();
            table.string("kind").unique();
            table.string("workspace");
            table.string("workspace_name");
            table.string("app");
            table.string("bot");
            table.text("encrypted_tokens");
            table.string("problem").nullable();
            // It said to slow down, or something is wrong...
            table.timestamp("send_after").nullable();
            table.timestamp("listen_after").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("chat_accounts", |table| {
            table.id();
            table.string("kind");
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("sender");
            table.string("chat");
            table.string("name");
            table.foreign_id("nano_id").nullable().constrained().null_on_delete();
            table.boolean("notices").default(true);
            table.string("read_up_to");
            table.timestamps();
            table.unique(["kind", "user_id"]);
            table.unique(["kind", "sender"]);
        })
        .await?;

    tx.schema()
        .create("chat_codes", |table| {
            table.id();
            table.string("kind");
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.string("hash").unique();
            table.timestamp("expires_at");
            table.timestamps();
            table.unique(["kind", "user_id"]);
        })
        .await?;

    // A row outlives its content, so the same message never counts twice...
    tx.schema()
        .create("chat_incoming", |table| {
            table.id();
            table.string("kind");
            table.string("key");
            table.string("sender");
            table.text("payload").nullable();
            table.integer("attempts").default(0);
            table.timestamp("not_before").nullable();
            table.timestamp("received_at");
            table.boolean("handled").default(false);
            table.unique(["kind", "key"]);
            table.index(["handled", "kind", "sender", "id"]);
        })
        .await?;

    tx.schema()
        .create("chat_outgoing", |table| {
            table.id();
            table.string("kind");
            table.string("chat");
            table.text("text");
            table.foreign_id("nano_id").nullable().constrained().cascade_on_delete();
            table.integer("attempts").default(0);
            table.timestamp("not_before").nullable();
            table.timestamps();
            table.index(["kind", "chat", "id"]);
        })
        .await?;

    tx.schema()
        .alter("message_requests", |table| {
            table.foreign_id("chat_account_id").nullable().constrained().cascade_on_delete();
        })
        .await
}
