use laravel::db::Transaction;

/// What a request from another nano leaves behind: whose words a tool's mark came from first, and who
/// a routine is for.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("unread_tools", |table| {
            // When the first of them was told, for whoever only heard of it...
            table.timestamp("told_at").nullable();
        })
        .await?;
    tx.schema()
        .alter("routines", |table| {
            table.json("on_behalf").nullable();
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.json("on_behalf").nullable();
        })
        .await
}
