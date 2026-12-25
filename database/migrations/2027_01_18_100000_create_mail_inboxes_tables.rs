use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("mail_inboxes", |table| {
            table.id();
            table.foreign_id("nano_id").unique().constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("mode");
            table.text("problem").nullable();
            table.timestamp("problem_at").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("mails_kept", |table| {
            table.id();
            table
                .foreign_id("mail_inbox_id")
                .references("mail_inboxes")
                .cascade_on_delete();
            // The run it woke its nano for...
            table.foreign_id("run_id").nullable().constrained().null_on_delete();
            table.string("mark");
            table.big_integer("number");
            table.string("digest");
            table.string("sender");
            table.string("sender_name").nullable();
            table.string("proof");
            table.text("subject");
            table.text("text");
            table.boolean("is_cut");
            table.json("files");
            table.json("thread");
            table.timestamp("received_at");
            table.timestamp("answered_at").nullable();
            table.text("answer_problem").nullable();
            table.timestamps();
            table.unique(["mail_inbox_id", "mark"]);
        })
        .await?;

    tx.schema()
        .alter("mails", |table| {
            table
                .foreign_id("mail_inbox_id")
                .nullable()
                .references("mail_inboxes")
                .cascade_on_delete();
        })
        .await?;

    tx.schema()
        .alter("mail_outgoing", |table| {
            table
                .foreign_id("kept_mail_id")
                .nullable()
                .references("mails_kept")
                .cascade_on_delete();
        })
        .await
}
