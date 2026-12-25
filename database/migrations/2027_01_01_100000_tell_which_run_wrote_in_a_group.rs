use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("group_messages", |table| {
            table.foreign_id("run_id").nullable().constrained().null_on_delete();
            table.index(["run_id"]);
        })
        .await
}
