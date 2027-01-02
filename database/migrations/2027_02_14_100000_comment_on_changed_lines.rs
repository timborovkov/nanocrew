use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            table.json("pull_comments").nullable();
        })
        .await?;
    tx.schema()
        .alter("group_messages", |table| {
            table.json("pull_comments").nullable();
        })
        .await
}
