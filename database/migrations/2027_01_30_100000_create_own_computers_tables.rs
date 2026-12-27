use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("own_computers", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("public_key").unique();
            table.string("system");
            table.string("runs_as");
            table.string("version");
            table.string("note").length(500).default("");
            table.boolean("asks").default(true);
            table.boolean("all_nanos").default(false);
            // Its owner stopped it there...
            table.boolean("paused").default(false);
            // When another program came with its key...
            table.timestamp("replaced_at").nullable();
            table.timestamp("last_seen_at").nullable();
            table.timestamps();
            table.unique(["user_id", "name"]);
        })
        .await?;

    tx.schema()
        .create("nano_own_computer", |table| {
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("own_computer_id").constrained().cascade_on_delete();
            table.unique(["own_computer_id", "nano_id"]);
        })
        .await?;

    tx.schema()
        .create("own_computer_codes", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            // It ends with the login it was made in...
            table.foreign_id("device_id").nullable().constrained().cascade_on_delete();
            table.string("code").unique();
            table.text("encrypted_secret");
            table.timestamp("expires_at");
            table.timestamps();
        })
        .await?;

    // What every connected computer knows this install by. There's at most one...
    tx.schema()
        .create("own_computer_keys", |table| {
            table.id();
            table.string("public_key");
            table.text("encrypted_private_key");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("own_commands", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("own_computer_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").nullable().constrained().null_on_delete();
            table.foreign_id("run_id").nullable().constrained().null_on_delete();
            table.string("chain");
            table.string("number").unique();
            table.text("command");
            table.text("folder").nullable();
            table.string("state");
            table.integer("exit_code").nullable();
            table.text("why").nullable();
            table.text("output").default("");
            // Someone said stop, but the computer hasn't said yet that it's over...
            table.boolean("stopping").default(false);
            table.timestamp("began_at");
            table.timestamp("ended_at").nullable();
            table.integer("reports").default(0);
            table.timestamps();
            table.index(["nano_id", "user_id", "state"]);
            table.index(["own_computer_id", "state"]);
            table.index("chain");
        })
        .await
}
