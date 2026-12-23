use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("telegram_bots", |table| {
            table.id();
            table.big_integer("telegram_id");
            table.string("username");
            table.text("encrypted_token");
            // Only while Telegram calls this server, instead of being asked...
            table.text("encrypted_secret").nullable();
            table.text("webhook_address").nullable();
            table.string("problem").nullable();
            // Telegram said to slow down, or something is wrong...
            table.timestamp("send_after").nullable();
            table.timestamp("ask_after").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("telegram_accounts", |table| {
            table.id();
            table.foreign_id("user_id").unique().constrained().cascade_on_delete();
            table.big_integer("telegram_id").unique();
            table.string("name");
            table.foreign_id("nano_id").nullable().constrained().null_on_delete();
            table.boolean("notices");
            table.boolean("blocked").default(false);
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("telegram_codes", |table| {
            table.id();
            table.foreign_id("user_id").unique().constrained().cascade_on_delete();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.string("hash").unique();
            table.timestamp("expires_at");
            table.timestamps();
        })
        .await?;

    // Everything Telegram sent. A row outlives its content, so the same update never counts twice...
    tx.schema()
        .create("telegram_updates", |table| {
            table.big_integer("id").primary();
            table.big_integer("sender_id");
            table.string("album").nullable();
            table.text("payload").nullable();
            table.integer("attempts").default(0);
            table.timestamp("not_before").nullable();
            table.timestamp("received_at");
            table.boolean("urgent");
            table.boolean("handled").default(false);
            table.index(["handled", "urgent", "received_at"]);
            table.index(["sender_id", "handled", "urgent", "received_at"]);
        })
        .await?;

    // The runs that Telegram waits for a reply from...
    tx.schema()
        .create("telegram_requests", |table| {
            table.id();
            table.foreign_id("run_id").unique().constrained().cascade_on_delete();
            table.foreign_id("telegram_account_id").constrained().cascade_on_delete();
            table.big_integer("sent_up_to").default(0);
            table.boolean("answered").default(false);
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("telegram_cards", |table| {
            table.id();
            table.foreign_id("telegram_account_id").constrained().cascade_on_delete();
            table.foreign_id("run_id").constrained().cascade_on_delete();
            table.big_integer("message_id");
            table.json("calls");
            table.string("token").unique();
            table.big_integer("sent_as").nullable();
            table.boolean("settled").default(false);
            table.timestamps();
            table.index(["settled", "run_id"]);
        })
        .await?;

    tx.schema()
        .create("telegram_outgoing", |table| {
            table.id();
            table.big_integer("chat_id");
            table.string("method");
            table.text("body");
            table.foreign_id("nano_id").nullable().constrained().cascade_on_delete();
            table
                .foreign_id("telegram_card_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
            table.integer("attempts").default(0);
            table.timestamp("not_before").nullable();
            table.timestamps();
            table.index(["chat_id", "id"]);
        })
        .await
}
