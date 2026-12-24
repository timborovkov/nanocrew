use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("uploads", |table| {
            table.string("folder").nullable();
        })
        .await?;

    tx.schema()
        .create("shared_files", |table| {
            table.id();
            table.foreign_id("exchange_id").nullable().constrained().cascade_on_delete();
            table
                .foreign_id("group_message_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
            table.foreign_id("run_id").nullable().constrained().null_on_delete();
            table.string("source");
            table.string("folder");
            table.string("name");
            table.string("media_type");
            table.big_integer("size");
            table.string("path");
            table.timestamps();
            table.index(["exchange_id"]);
            table.index(["group_message_id"]);
            table.index(["run_id"]);
        })
        .await
}
