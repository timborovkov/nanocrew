use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mcp_servers", |table| {
            table.string("kind").default("mcp");
            table.string("description_address").length(2048).nullable();
        })
        .await?;

    tx.schema()
        .alter("mcp_tools", |table| {
            table.json("operation").nullable();
        })
        .await
}
