use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("awaited_commands", |table| {
            table.id();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            // The run in which the nano hears of it. Empty while it still waits...
            table.foreign_id("run_id").nullable().constrained().cascade_on_delete();
            table.string("chain");
            table.string("command");
            table.string("what");
            table.text("outcome").nullable();
            table.timestamps();
            table.index(["nano_id", "command"]);
        })
        .await
}
