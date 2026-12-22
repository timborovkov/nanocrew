use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("model_connections", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("provider");
            table.string("address").length(2048).nullable();
            table.text("encrypted_key").nullable();
            table.string("key_hint").nullable();
            table.json("models");
            table.boolean("checked");
            table.string("version");
            table.timestamps();
        })
        .await
}
