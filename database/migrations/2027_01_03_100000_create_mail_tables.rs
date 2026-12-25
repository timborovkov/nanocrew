use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("mailboxes", |table| {
            table.id();
            table.string("address");
            table.string("imap_host");
            table.integer("imap_port");
            table.string("smtp_host");
            table.integer("smtp_port");
            table.string("username");
            table.text("encrypted_password");
            table.boolean("at_home");
            // Up to where it was read. After a restore nobody knows, and then only what comes next counts...
            table.big_integer("numbering").nullable();
            table.big_integer("read_up_to").nullable();
            table.string("reading_problem").nullable();
            table.string("sending_problem").nullable();
            table.timestamp("read_after").nullable();
            table.timestamp("send_after").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("mail_accounts", |table| {
            table.id();
            table.foreign_id("user_id").unique().constrained().cascade_on_delete();
            table.string("address").unique();
            table.foreign_id("nano_id").nullable().constrained().null_on_delete();
            table.text("problem").nullable();
            table.json("lost").default("[]");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("mail_codes", |table| {
            table.id();
            table.foreign_id("user_id").unique().constrained().cascade_on_delete();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.string("hash").unique();
            // Once it came by mail: where from, and the code that went back there...
            table.string("address").nullable();
            table.string("reply_hash").nullable();
            table.integer("tries").default(0);
            table.text("problem").nullable();
            table.timestamp("expires_at");
            table.timestamps();
        })
        .await?;

    // Only mails that say they're from a linked address, or bring a code. What they say stays in the mailbox...
    tx.schema()
        .create("mails", |table| {
            table.id();
            table
                .foreign_id("mail_account_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
            table.foreign_id("mail_code_id").nullable().constrained().cascade_on_delete();
            table.big_integer("number");
            table.timestamp("received_at").nullable();
            table.text("subject").default("");
            table.json("thread").nullable();
            table.json("tagged").nullable();
            table.integer("attempts").default(0);
            table.timestamp("not_before").nullable();
            table.boolean("holds_others").default(false);
            table.boolean("handled").default(false);
            table.timestamps();
            table.index(["handled", "id"]);
        })
        .await?;

    tx.schema()
        .create("mails_waiting", |table| {
            table.id();
            table.foreign_id("mail_account_id").constrained().cascade_on_delete();
            table.foreign_id("mail_id").references("mails").cascade_on_delete();
            table.json("nano_ids");
            table.timestamp("sent_at");
            table.text("text");
            table.timestamps();
        })
        .await?;

    // It outlives the account, or someone could send a mail again after it's linked anew...
    tx.schema()
        .create("mail_fingerprints", |table| {
            table.string("fingerprint").primary();
            table.timestamp("expires_at");
        })
        .await?;

    tx.schema()
        .create("mail_outgoing", |table| {
            table.id();
            table
                .foreign_id("mail_account_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
            table.foreign_id("mail_code_id").nullable().constrained().cascade_on_delete();
            table.foreign_id("nano_id").nullable().constrained().cascade_on_delete();
            table.string("recipient");
            table.text("letter");
            table.integer("attempts").default(0);
            table.timestamp("not_before").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .alter("message_requests", |table| {
            table.foreign_id("mail_id").nullable().references("mails").cascade_on_delete();
        })
        .await
}
