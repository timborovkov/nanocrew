use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("uploads", |table| {
            table.id();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("run_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("media_type");
            table.big_integer("size");
            table.string("path");
            table.timestamps();
            table.index(["nano_id", "id"]);
            table.index(["run_id"]);
        })
        .await
}
