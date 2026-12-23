use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("space_invites", |table| {
            table.id();
            table.foreign_id("space_id").constrained().cascade_on_delete();
            table.foreign_id("invited_by").references("users").cascade_on_delete();
            table.string("token_hash").unique();
            table.string("email").nullable();
            table.timestamp("expires_at");
            table.timestamp("used_at").nullable();
            table.timestamps();
            table.index(["space_id", "invited_by"]);
        })
        .await
}
