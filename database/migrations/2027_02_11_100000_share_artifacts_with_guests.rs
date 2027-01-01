use laravel::db::Transaction;

/// People from outside a space who may open one artifact in it.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("guest_links", |table| {
            table.id();
            table.foreign_id("page_id").constrained().cascade_on_delete();
            table.foreign_id("invited_by").references("users").cascade_on_delete();
            table.string("role");
            table.string("token_hash").unique();
            table.timestamp("expires_at").nullable();
            table.integer("most_uses").nullable();
            table.integer("uses").default(0);
            table.timestamps();
            table.index("page_id");
        })
        .await?;

    tx.schema()
        .create("page_guests", |table| {
            table.id();
            table.foreign_id("page_id").constrained().cascade_on_delete();
            table
                .foreign_id("link_id")
                .nullable()
                .references("guest_links")
                .null_on_delete();
            // Nobody, once they left the space. Their guests stay...
            table
                .foreign_id("invited_by")
                .nullable()
                .references("users")
                .null_on_delete();
            table.string("name");
            table.string("role");
            table.string("token_hash").unique();
            table.timestamp("last_seen_at");
            table.timestamps();
            table.index("page_id");
            table.index("link_id");
        })
        .await?;

    // What's a guest's own belongs to no user either, so these have to tell it from what's shared...
    for statement in ["DROP INDEX one_shared_entry", "DROP INDEX one_own_entry"] {
        tx.query(statement).statement().await?;
    }

    tx.schema()
        .alter("artifact_entries", |table| {
            table
                .foreign_id("guest_id")
                .nullable()
                .references("page_guests")
                .cascade_on_delete();
            table.index("guest_id");
        })
        .await?;

    for statement in [
        "CREATE UNIQUE INDEX one_shared_entry ON artifact_entries (page_id, key) WHERE user_id IS NULL AND guest_id IS NULL",
        "CREATE UNIQUE INDEX one_own_entry ON artifact_entries (page_id, user_id, key) WHERE user_id IS NOT NULL",
        "CREATE UNIQUE INDEX one_guest_entry ON artifact_entries (page_id, guest_id, key) WHERE guest_id IS NOT NULL",
    ] {
        tx.query(statement).statement().await?;
    }

    Ok(())
}
