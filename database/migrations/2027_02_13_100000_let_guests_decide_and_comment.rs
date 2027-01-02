use laravel::db::Transaction;

/// Some guests decide about the others, guests can comment, and another nano can get to change an artifact.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("guest_links", |table| {
            // The guest who made it, if one did. It ends with them...
            table
                .foreign_id("guest_id")
                .nullable()
                .references("page_guests")
                .cascade_on_delete();
            table.index("guest_id");
        })
        .await?;

    tx.schema()
        .alter("page_guests", |table| {
            table
                .foreign_id("let_in_by")
                .nullable()
                .references("page_guests")
                .null_on_delete();
            table.index("let_in_by");
        })
        .await?;

    tx.schema()
        .alter("pages", |table| {
            // Guests only get to comments from after this one...
            table.big_integer("comments_since").nullable();
        })
        .await?;
    // Nobody knew that guests would read what's there already...
    tx.query(
        "UPDATE pages SET comments_since = COALESCE(
            (SELECT MAX(id) FROM artifact_comments WHERE page_id = pages.id), 0
        ) WHERE guests_since IS NOT NULL",
    )
    .statement()
    .await?;

    tx.schema()
        .alter("artifact_comments", |table| {
            table.boolean("for_guest").default(false);
        })
        .await?;

    tx.schema()
        .create("page_nanos", |table| {
            table.id();
            table.foreign_id("page_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.string("role");
            table.timestamps();
            table.unique(["page_id", "nano_id"]);
            table.index("nano_id");
        })
        .await
}
