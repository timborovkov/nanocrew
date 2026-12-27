use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.timestamp("nanos_tidy_since").nullable();
        })
        .await?;

    tx.schema()
        .alter("memories", |table| {
            table.boolean("settled").default(false);
        })
        .await?;

    tx.schema()
        .create("tidyings", |table| {
            table.id();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.boolean("unchecked");
            table.timestamp("began_at");
            table.timestamp("ended_at").nullable();
            table.json("changes");
            table.timestamp("restored_at").nullable();
            table
                .foreign_id("restored_by")
                .nullable()
                .references("users")
                .null_on_delete();
            table.integer("stayed").default(0);
            table.timestamps();
            table.index(["nano_id", "user_id", "unchecked", "id"]);
        })
        .await
}
