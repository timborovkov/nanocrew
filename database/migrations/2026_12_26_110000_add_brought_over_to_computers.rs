use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("computers", |table| {
            table.timestamp("brought_over_at").nullable();
            table.string("brought_to").nullable();
            table.text("bring_problem").nullable();
        })
        .await
}
