use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            table.string("chain").default("");
            table.integer("depth").default(0);
            table
                .foreign_id("group_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
            table.foreign_id("group_message_id").nullable();
            table.boolean("may_pass").default(false);
            table.foreign_id("exchange_id").nullable();
            table.foreign_id("answer_to").nullable();
            table.timestamp("outside_at").nullable();
            table.index(["chain", "status"]);
            table.index(["exchange_id"]);
            table.index(["group_message_id"]);
        })
        .await?;

    // Each run so far was a request of its own...
    db::query!("UPDATE runs SET chain = 'run-' || id").update().await?;

    Ok(())
}
