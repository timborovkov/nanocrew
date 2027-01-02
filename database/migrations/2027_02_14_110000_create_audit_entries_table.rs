use laravel::db::Transaction;

/// What was done, by whom, and who allowed it. See `actions::audit`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("audit_entries", |table| {
            table.id();
            // No foreign keys, because what happened stays in here when what it's about is gone...
            table.big_integer("space_id").unsigned().nullable();
            table.big_integer("user_id").unsigned().nullable();
            table.big_integer("guest_id").unsigned().nullable();
            table.big_integer("nano_id").unsigned().nullable();
            table.big_integer("run_id").unsigned().nullable();
            table.string("area");
            table.string("did");
            table.string("tool").nullable();
            table.string("decision").nullable();
            table.string("about").nullable();
            table.big_integer("about_id").unsigned().nullable();
            table.string("site").nullable();
            table.string("detail").nullable();
            table.string("last_name").nullable();
            table.boolean("is_private").default(false);
            table.timestamp("created_at");
            table.index(["space_id", "id"]);
            table.index(["user_id", "id"]);
            table.index(["space_id", "did"]);
            table.index(["created_at"]);
        })
        .await?;

    // Entries are only added, and deleted once they're too old...
    tx.query(
        "CREATE TRIGGER audit_entries_stay BEFORE UPDATE ON audit_entries
        BEGIN SELECT RAISE(ABORT, 'an entry of the audit log never changes'); END",
    )
    .statement()
    .await?;

    tx.schema()
        .create("audit_settings", |table| {
            table.id();
            table.string("kept_for");
            table.timestamps();
        })
        .await
}
