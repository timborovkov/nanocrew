use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("mcp_servers", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("slug");
            table.string("address").length(2048);
            table.string("sign_in");
            table.string("header_name").nullable();
            table.text("encrypted_secret").nullable();
            table.text("scope").nullable();
            table.boolean("all_nanos");
            table.boolean("needs_sign_in");
            table.text("problem").nullable();
            table.string("version");
            table.timestamp("listed_at").nullable();
            table.timestamp("checked_at").nullable();
            table.timestamps();
            table.unique(["user_id", "slug"]);
        })
        .await?;

    tx.schema()
        .create("mcp_server_nano", |table| {
            table.foreign_id("mcp_server_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.unique(["mcp_server_id", "nano_id"]);
        })
        .await
}
