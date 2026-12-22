use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("nanos", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.text("job");
            table.text("memory").default("");
            table.boolean("auto_approve").default(false);
            table.string("conversation_id").unique();
            table.string("sandbox").unique();
            table.timestamps();
        })
        .await
}
