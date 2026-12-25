use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // A nano or a group, and never both...
    tx.schema()
        .create("pins", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").nullable().constrained().cascade_on_delete();
            table.foreign_id("group_id").nullable().constrained().cascade_on_delete();
            table.timestamps();
            table.unique(["user_id", "nano_id"]);
            table.unique(["user_id", "group_id"]);
            table.index("nano_id");
            table.index("group_id");
        })
        .await
}
