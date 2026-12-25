use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("registered_apps", |table| {
            table.id();
            table.string("registrar");
            // Empty for the one that everyone on this install signs in with...
            table.foreign_id("user_id").nullable().constrained().cascade_on_delete();
            table.text("client_id");
            table.text("encrypted_secret");
            table.timestamps();
            table.unique(["registrar", "user_id"]);
        })
        .await
}
