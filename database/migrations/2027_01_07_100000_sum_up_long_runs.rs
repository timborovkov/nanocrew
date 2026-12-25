use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            table.json("summary").nullable();
            table.big_integer("summary_until").nullable();
        })
        .await
}
