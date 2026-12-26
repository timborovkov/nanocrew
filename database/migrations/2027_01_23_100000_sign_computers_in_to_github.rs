use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mcp_servers", |table| {
            table.boolean("on_computers").default(false);
        })
        .await
}
