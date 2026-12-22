use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            table.boolean("steers").default(false);
            table.big_integer("message_id").nullable();
        })
        .await
}
