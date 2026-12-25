use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // One row at most, for the whole install. Without it, no nano can call anyone...
    tx.schema()
        .create("call_settings", |table| {
            table.id();
            table.string("account");
            table.text("encrypted_token");
            table.string("number");
            table.text("allowed");
            table.text("refused");
            table.string("model");
            table.integer("most_minutes");
            table.integer("most_a_day");
            table.boolean("shared");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("phone_calls", |table| {
            table.id();
            // Without a nano or a person, someone still has to hang up...
            table.foreign_id("nano_id").nullable().constrained().null_on_delete();
            table.foreign_id("user_id").nullable().constrained().null_on_delete();
            table.foreign_id("run_id").nullable().constrained().null_on_delete();
            table.string("account");
            table.string("sid").nullable();
            table.string("token_hash");
            table.string("number");
            table.string("who");
            table.text("goal");
            table.json("facts");
            table.string("language").nullable();
            table.integer("most_seconds");
            table.string("status");
            table.text("question").nullable();
            table.json("said");
            table.text("outcome").nullable();
            table.text("ending").nullable();
            table.timestamp("answered_at").nullable();
            table.timestamp("over_at").nullable();
            table.timestamps();
            table.index(["nano_id", "user_id"]);
        })
        .await
}
