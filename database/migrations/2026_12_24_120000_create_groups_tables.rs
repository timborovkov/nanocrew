use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("groups", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("seats", |table| {
            table.id();
            table.foreign_id("group_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.string("conversation_id");
            table.timestamps();
            table.unique(["group_id", "nano_id"]);
        })
        .await?;

    tx.schema()
        .create("group_messages", |table| {
            table.id();
            table.foreign_id("group_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").nullable().constrained().null_on_delete();
            table.string("author").nullable();
            table.text("text");
            table.json("recipients");
            table.json("mark").nullable();
            table.timestamps();
            table.index(["group_id", "id"]);
        })
        .await
}
