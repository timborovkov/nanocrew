use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mails", |table| {
            table.string("silent_key").nullable();
        })
        .await
}
