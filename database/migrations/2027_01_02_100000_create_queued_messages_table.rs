use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("queued_messages", |table| {
            table.id();
            table.foreign_id("nano_id").nullable().constrained().cascade_on_delete();
            table.foreign_id("group_id").nullable().constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.text("text");
            table.json("files");
            table.json("mentions");
            table.string("reply_to").nullable();
            table
                .foreign_id("question_id")
                .nullable()
                .references("group_messages")
                .null_on_delete();
            table.integer("position");
            table.string("paused").nullable();
            table.text("problem").nullable();
            table.timestamps();
            table.index(["nano_id"]);
            table.index(["group_id"]);
        })
        .await
}
