use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("mcp_tools", |table| {
            table.id();
            table.foreign_id("mcp_server_id").constrained().cascade_on_delete();
            table.string("name");
            table.text("description");
            table.json("input_schema");
            table.boolean("read_only");
            table.string("problem").nullable();
            table.string("fingerprint");
            table.string("approved_fingerprint").nullable();
            table.string("rule");
            table.boolean("offered");
            table.timestamp("changed_at");
            table.timestamps();
            table.unique(["mcp_server_id", "name"]);
        })
        .await
}
