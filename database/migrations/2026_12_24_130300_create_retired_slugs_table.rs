use laravel::db::Transaction;

/// What the tools of removed servers were called after. Chats still name those tools, so a new
/// server can't have the same.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("retired_slugs", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("slug");
            table.unique(["user_id", "slug"]);
        })
        .await
}
