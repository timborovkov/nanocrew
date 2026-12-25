use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("screenshots", |table| {
            table.big_integer("run_id").nullable();
            table.json("view").nullable();
        })
        .await
}
