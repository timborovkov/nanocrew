use laravel::db::Transaction;

/// What people say about an artifact, and what its nano answers.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("artifact_comments", |table| {
            table.id();
            table.foreign_id("page_id").constrained().cascade_on_delete();
            table
                .foreign_id("parent_id")
                .nullable()
                .references("artifact_comments")
                .cascade_on_delete();
            table.integer("revision");
            table.json("spot").nullable();
            table.text("text");
            table.json("by");
            table.string("form_key").nullable();
            table.timestamp("seen_at").nullable();
            table.timestamp("resolved_at").nullable();
            table.timestamps();
            table.unique(["page_id", "form_key"]);
            table.index("parent_id");
        })
        .await
}
