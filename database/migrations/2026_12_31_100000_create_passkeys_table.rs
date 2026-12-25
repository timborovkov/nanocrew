use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("passkeys", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("site");
            table.string("credential_id").length(1400).unique();
            table.string("user_handle");
            table.text("public_key");
            table.json("transports");
            table.big_integer("uses").default(0);
            table.boolean("can_be_synced");
            table.timestamp("copied_at").nullable();
            table.timestamp("last_used_at").nullable();
            table.timestamps();
        })
        .await
}
