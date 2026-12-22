use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("screenshots", |table| {
            table.id();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.text("address");
            table.binary("image");
            table.timestamps();
            table.index(["nano_id", "id"]);
        })
        .await
}
