use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("helpers", |table| {
            table.id();
            table.foreign_id("run_id").constrained().cascade_on_delete();
            table.string("call_id");
            table.string("name");
            table.text("task");
            table.string("status");
            table.text("result").nullable();
            table.timestamps();
            table.index(["run_id", "id"]);
        })
        .await
}
