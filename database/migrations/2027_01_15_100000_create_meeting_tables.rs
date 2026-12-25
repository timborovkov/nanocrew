use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // One row at most, for the whole install. Without it, nobody can send a nano to a meeting...
    tx.schema()
        .create("meeting_settings", |table| {
            table.id();
            table.string("service");
            table.string("address");
            table.text("encrypted_key");
            table.boolean("shared");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("meetings", |table| {
            table.id();
            // Without a nano or a person it still has to be fetched out of the call...
            table.foreign_id("nano_id").nullable().constrained().null_on_delete();
            table.foreign_id("user_id").nullable().constrained().null_on_delete();
            table.foreign_id("run_id").nullable().constrained().null_on_delete();
            table.string("service");
            table.string("address");
            table.string("visit").nullable();
            table.string("platform");
            table.string("code");
            table.text("purpose");
            table.string("status");
            table.text("problem").nullable();
            table.boolean("kept_there").default(true);
            table.timestamp("joined_at").nullable();
            table.timestamp("over_at").nullable();
            table.timestamps();
            table.index(["nano_id", "user_id"]);
        })
        .await
}
