use laravel::db::Transaction;

/// Until now the order was the one they were pinned in.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("pins", |table| {
            table.integer("position").default(0);
        })
        .await?;

    tx.query("UPDATE pins SET position = id").update().await?;

    Ok(())
}
