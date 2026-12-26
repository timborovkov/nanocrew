use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("saved_logins", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("site").length(2048);
            table.string("username");
            table.text("encrypted_password");
            table.text("encrypted_code_key").nullable();
            table.boolean("all_nanos");
            table.boolean("asks").default(true);
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("nano_saved_login", |table| {
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("saved_login_id").constrained().cascade_on_delete();
            table.unique(["saved_login_id", "nano_id"]);
        })
        .await
}
