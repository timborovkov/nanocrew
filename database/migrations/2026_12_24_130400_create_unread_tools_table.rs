use laravel::db::Transaction;

/// The connected tools a run was told about before their owner had looked at them, itself or by a
/// run it could see. Looking at one removes its rows.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("unread_tools", |table| {
            table.id();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("run_id").constrained().cascade_on_delete();
            // Kept when the tool is gone, because the chat still followed from it...
            table.big_integer("mcp_tool_id");
            table.string("fingerprint");
            // Whether the run could only see another one that was told...
            table.boolean("repeated").default(false);
            table.unique(["run_id", "mcp_tool_id", "fingerprint"]);
            table.index("nano_id");
        })
        .await
}
