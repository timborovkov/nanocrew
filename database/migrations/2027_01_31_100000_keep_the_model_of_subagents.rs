use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("subagents", |table| {
            table.string("model_name").nullable();
        })
        .await
}
