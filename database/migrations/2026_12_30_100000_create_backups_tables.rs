use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // One row, made the first time someone saves it...
    tx.schema()
        .create("backup_schedules", |table| {
            table.id();
            table.boolean("enabled");
            table.json("days");
            table.string("time");
            table.integer("keep");
            table.timestamp("next_run_at").nullable();
            table.boolean("told").default(false);
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("backup_runs", |table| {
            table.id();
            table.boolean("automatic");
            table.string("status").index();
            table.integer("attempts").default(1);
            table.string("file").nullable();
            table.big_integer("bytes").nullable();
            table.string("checksum").nullable();
            table.json("nanos").default("{}");
            table.json("missing").default("[]");
            table.text("problem").nullable();
            table.json("notes");
            table.timestamps();
        })
        .await
}
