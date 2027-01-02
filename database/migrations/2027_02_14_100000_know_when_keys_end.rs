use laravel::db::Transaction;

/// Keys and sign-ins can have an end, and a model provider can stop taking a key.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for name in ["model_connections", "mcp_servers"] {
        tx.schema()
            .alter(name, |table| {
                table.timestamp("expires_at").nullable();
                table.boolean("expires_typed").default(false);
                table.boolean("told_soon").default(false);
                table.integer("key_failures").default(0);
                table.timestamp("failing_since").nullable();
            })
            .await?;
    }

    tx.schema()
        .alter("model_connections", |table| {
            table.timestamp("refused_at").nullable();
        })
        .await
}
