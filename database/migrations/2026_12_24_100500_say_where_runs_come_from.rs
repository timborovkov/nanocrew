use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            table.boolean("on_schedule").default(false);
            table.boolean("planned_by_run").default(false);
        })
        .await
}
