use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("questions", |table| {
            table.id();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("group_id").nullable().constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            // The run that asked...
            table.foreign_id("run_id").constrained().cascade_on_delete();
            table.text("text");
            table.json("options");
            table.string("status").default("open");
            table.integer("picked").nullable();
            table.json("mark").nullable();
            table.boolean("told").default(false);
            table.timestamps();
            table.index(["user_id", "nano_id", "status"]);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.foreign_id("question_id").nullable().constrained().null_on_delete();
            table.string("picked").nullable();
        })
        .await?;

    tx.schema()
        .alter("queued_messages", |table| {
            // Its `question_id` is one that a nano only wrote...
            table
                .foreign_id("open_question_id")
                .nullable()
                .references("questions")
                .null_on_delete();
        })
        .await?;

    tx.schema()
        .alter("group_messages", |table| {
            table.string("picked").nullable();
        })
        .await
}
