use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("work_histories", |table| {
            table.id();
            table.foreign_id("user_id").unique().constrained().cascade_on_delete();
            table.string("service");
            table
                .foreign_id("mcp_server_id")
                .unique()
                .constrained()
                .cascade_on_delete();
            table.boolean("reports").default(true);
            table.string("about").length(1000);
            table.timestamps();
        })
        .await
}
