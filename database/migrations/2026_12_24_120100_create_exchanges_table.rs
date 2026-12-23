use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("exchanges", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("chain");
            table.foreign_id("parent_id").nullable();
            table
                .foreign_id("asker_id")
                .nullable()
                .references("nanos")
                .null_on_delete();
            table.string("asker_name");
            table
                .foreign_id("asked_id")
                .nullable()
                .references("nanos")
                .null_on_delete();
            table.string("asked_name");
            table.foreign_id("group_id").nullable().constrained().null_on_delete();
            table.integer("depth");
            table.string("mode");
            table.string("status");
            table.text("request");
            table.text("answer").nullable();
            table.timestamps();
            table.index(["chain", "status"]);
            table.index(["asker_id", "status"]);
            table.index(["asked_id", "status"]);
        })
        .await
}
