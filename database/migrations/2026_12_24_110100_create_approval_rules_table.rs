use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("approval_rules", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("kind");
            table.string("value");
            table.string("effect");
            table.timestamps();
            table.unique(["user_id", "kind", "value"]);
        })
        .await
}
