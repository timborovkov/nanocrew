use laravel::db::Transaction;

/// What each coding agent works on and does, for a line in the chat and a panel beside it.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("coding_sessions", |table| {
            // The call that sent it off last...
            table.string("call_id").default("");
            table.text("task").default("");
            // How its latest turn went, as soon as anyone knows. None for those from before this too...
            table.string("ended").nullable();
            table.timestamp("ended_at").nullable();
            // All turns that are over...
            table.big_integer("worked_ms").default(0);
            table.text("error").nullable();
            table.integer("steps_read").default(0);
            table
                .foreign_id("opened_pull_id")
                .nullable()
                .references("pull_requests")
                .null_on_delete();
            table.boolean("quiet").default(false);
        })
        .await?;
    tx.query("UPDATE coding_sessions SET opened_pull_id = pull_request_id")
        .update()
        .await?;

    tx.schema()
        .create("coding_steps", |table| {
            table.id();
            table.foreign_id("coding_session_id").constrained().cascade_on_delete();
            table.string("kind");
            table.text("text");
            table.timestamps();
            table.index("coding_session_id");
        })
        .await
}
