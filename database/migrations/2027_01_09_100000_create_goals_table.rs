use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("goals", |table| {
            table.id();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("run_id").nullable().constrained().null_on_delete();
            table.text("text");
            table.string("status").default("active");
            table.text("note").nullable();
            table.timestamp("wakes_at").nullable();
            table.integer("idle").default(0);
            table.integer("failures").default(0);
            table.integer("rejected").default(0);
            table.timestamp("told_at");
            table.timestamps();
        })
        .await?;

    // However many tabs or servers are at it, a nano keeps at one thing for each person...
    tx.query(
        "CREATE UNIQUE INDEX one_open_goal ON goals (nano_id, user_id)
        WHERE status IN ('active', 'needs_you', 'paused')",
    )
    .statement()
    .await?;

    Ok(())
}
