use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("sso_settings", |table| {
            table.id();
            table.string("name");
            table.string("issuer");
            table.string("client_id");
            table.text("encrypted_secret").nullable();
            table.json("domains");
            table.boolean("required").default(false);
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("sso_accounts", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("issuer");
            table.string("subject");
            table.string("email").nullable();
            table.timestamp("last_used_at");
            table.timestamps();
            table.unique(["issuer", "subject"]);
            table.unique(["user_id", "issuer"]);
        })
        .await?;

    tx.schema()
        .alter("users", |table| {
            table.boolean("has_password").default(true);
        })
        .await?;

    tx.schema()
        .alter("devices", |table| {
            table.timestamp("sso_at").nullable();
        })
        .await?;

    tx.schema()
        .alter("push_subscriptions", |table| {
            table.big_integer("device_id").nullable();
        })
        .await
}
