use laravel::db::Transaction;

/// Answers that nanos laid out in a chat, with their pictures.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("layouts", |table| {
            table.id();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("run_id").constrained().cascade_on_delete();
            table.foreign_id("group_id").nullable().constrained().cascade_on_delete();
            table.json("root");
            table.timestamps();
            table.index("nano_id");
            table.index("run_id");
            table.index("group_id");
        })
        .await?;

    tx.schema()
        .create("layout_pictures", |table| {
            table.id();
            table.foreign_id("layout_id").constrained().cascade_on_delete();
            table.integer("number");
            table.string("media_type");
            table.binary("image");
            table.timestamps();
            table.unique(["layout_id", "number"]);
        })
        .await
}
