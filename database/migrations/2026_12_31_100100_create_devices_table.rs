use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("devices", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("token_hash").unique();
            table.text("user_agent");
            table.string("remember_hash").nullable();
            table.boolean("is_remembered").default(false);
            table.timestamp("last_seen_at");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .alter("users", |table| {
            table.timestamp("logged_out_elsewhere_at").nullable();
        })
        .await
}
