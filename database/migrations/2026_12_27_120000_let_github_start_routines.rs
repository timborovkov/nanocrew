use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("routines", |table| {
            table.string("github_id").nullable().unique();
            table.text("encrypted_github_secret").nullable();
            table.integer("github_version").default(0);
            table.json("github_events").default("[]");
            table.boolean("events_after_outside").default(false);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.string("github_event").nullable();
        })
        .await?;

    tx.schema()
        .alter("skipped_events", |table| {
            table.string("github_event").nullable();
        })
        .await?;

    tx.schema()
        .create("github_deliveries", |table| {
            table.id();
            table.foreign_id("routine_id").constrained().cascade_on_delete();
            table.string("event");
            table.string("delivery_id");
            table.string("signature");
            table.text("body").nullable();
            table.integer("bytes");
            table.foreign_id("run_id").nullable().constrained().null_on_delete();
            table.timestamp("created_at");
            table.unique(["routine_id", "delivery_id"]);
            table.unique(["routine_id", "signature"]);
        })
        .await
}
