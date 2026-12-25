use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("computers", |table| {
            table.big_integer("tailnet_by").nullable().index();
        })
        .await
}
