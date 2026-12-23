use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("routines", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.string("name");
            table.text("instruction");
            table.json("schedule");
            table.boolean("active").default(true);
            table.timestamp("next_run_at").nullable();
            table.integer("failures").default(0);
            table.string("webhook_id").nullable().unique();
            table.text("encrypted_webhook_key").nullable();
            table.timestamps();
            table.index(["nano_id", "id"]);
            table.index(["next_run_at"]);
        })
        .await
}
