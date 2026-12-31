use laravel::db::Transaction;

/// What went wrong in HTML artifacts, for whoever had one open.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("artifact_problems", |table| {
            table.id();
            table.foreign_id("page_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.integer("revision");
            table.string("kind");
            table.text("says");
            table.timestamps();
            table.index(["page_id", "user_id"]);
            table.index("user_id");
        })
        .await
}
