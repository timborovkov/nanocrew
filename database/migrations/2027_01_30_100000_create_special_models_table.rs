use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("special_models", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("specialty");
            // Without its connection there's nothing to ask, so the nano's own model does it again...
            table
                .foreign_id("model_connection_id")
                .constrained()
                .cascade_on_delete();
            table.string("model_name");
            table.timestamps();

            table.unique(["user_id", "specialty"]);
        })
        .await
}
