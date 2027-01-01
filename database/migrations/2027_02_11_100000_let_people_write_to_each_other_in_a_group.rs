use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("group_messages", |table| {
            // No nano was asked...
            table.boolean("for_people").default(false);
        })
        .await
}
