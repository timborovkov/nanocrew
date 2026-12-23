use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("computers", |table| {
            table.string("brought").nullable();
            table.string("brought_to").nullable();
            table.text("bring_problem").nullable();
        })
        .await
}
