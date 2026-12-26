use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("coding_workplaces", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("repository");
            table.string("branch").nullable();
            table.string("note").length(500);
            table.boolean("all_nanos");
            table.boolean("asks").default(true);
            table.timestamps();
            table.unique(["user_id", "name"]);
        })
        .await?;

    tx.schema()
        .create("coding_workplace_nano", |table| {
            table.foreign_id("coding_workplace_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.unique(["coding_workplace_id", "nano_id"]);
        })
        .await?;

    tx.schema()
        .create("coding_sessions", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            // Without its nano it's stopped, and only then forgotten...
            table.foreign_id("nano_id").nullable().constrained().null_on_delete();
            table
                .foreign_id("coding_workplace_id")
                .nullable()
                .constrained()
                .null_on_delete();
            // The run in which the nano hears how it went...
            table.foreign_id("run_id").nullable().constrained().null_on_delete();
            // The run that sent Claude Code off...
            table
                .foreign_id("begun_by")
                .nullable()
                .references("runs")
                .null_on_delete();
            table.string("workplace");
            table.string("repository");
            table.string("what");
            table.string("session");
            table.string("chain");
            table.big_integer("asked_in");
            table.integer("turns");
            table.big_integer("mark");
            // Only while it works. Empty until the computer has begun...
            table.string("command").nullable();
            table.text("outcome").nullable();
            table.timestamp("began_at");
            table.timestamps();
            table.index(["nano_id", "command"]);
        })
        .await
}
