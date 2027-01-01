use laravel::db::Transaction;

/// Guests can write to the nano that made what was shared with them, and some can change it.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("page_guests", |table| {
            // What a guest and the nano say to each other. Empty until they write...
            table.string("conversation_id").nullable();
        })
        .await?;

    tx.schema()
        .alter("pages", |table| {
            table.integer("guest_messages_a_day").default(30);
            // Guests who may go back never get to versions from before this one...
            table.integer("guests_since").nullable();
        })
        .await?;

    // Nobody who has guests already was told that these would cost them something, so they turn it on themselves...
    tx.query(
        "UPDATE pages SET guests_since = revision, guest_messages_a_day = 0
        WHERE id IN (SELECT page_id FROM guest_links UNION SELECT page_id FROM page_guests)",
    )
    .statement()
    .await?;

    tx.schema()
        .alter("runs", |table| {
            // Without one, a guest's run would be in the nano's own chat. So it goes with them...
            table
                .foreign_id("guest_id")
                .nullable()
                .references("page_guests")
                .cascade_on_delete();
        })
        .await?;
    tx.query("CREATE INDEX runs_of_guests ON runs (guest_id) WHERE guest_id IS NOT NULL")
        .statement()
        .await?;

    // Apart from the runs, because whoever leaves and joins again would start from nothing...
    tx.schema()
        .create("guest_messages", |table| {
            table.id();
            table.foreign_id("page_id").constrained().cascade_on_delete();
            // No key to the guest, who may be gone...
            table.big_integer("guest_id");
            table.timestamp("created_at");
            table.index("page_id");
        })
        .await?;

    Ok(())
}
