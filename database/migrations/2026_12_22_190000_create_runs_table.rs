use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("runs", |table| {
            table.id();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.string("trigger");
            table.string("status");
            table.text("prompt");
            table.boolean("prompt_saved").default(false);
            table.boolean("approved").nullable();
            table.integer("attempts").default(0);
            table.text("error").nullable();
            table.timestamps();
            table.index(["nano_id", "status", "id"]);
        })
        .await
}
