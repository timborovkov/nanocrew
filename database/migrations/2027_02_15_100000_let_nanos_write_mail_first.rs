use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mailboxes", |table| {
            table.boolean("writes_first").default(false);
            table.integer("most_a_day").default(20);
        })
        .await?;

    tx.schema()
        .create("mails_sent", |table| {
            table.id();
            // The limit still counts them without one...
            table
                .foreign_id("mail_inbox_id")
                .nullable()
                .references("mail_inboxes")
                .null_on_delete();
            table
                .foreign_id("kept_mail_id")
                .nullable()
                .references("mails_kept")
                .null_on_delete();
            table.string("message_id").index();
            table.json("recipients");
            table.json("copies");
            table.integer("strangers");
            table.text("subject");
            table.text("text");
            table.json("files");
            table.timestamp("sent_at").nullable();
            table.text("problem").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .alter("mails_kept", |table| {
            table
                .foreign_id("sent_mail_id")
                .nullable()
                .references("mails_sent")
                .null_on_delete();
        })
        .await?;

    tx.schema()
        .alter("mail_outgoing", |table| {
            table
                .foreign_id("sent_mail_id")
                .nullable()
                .references("mails_sent")
                .cascade_on_delete();
            table.json("others").nullable();
            table.timestamp("handed_over_at").nullable();
        })
        .await
}
