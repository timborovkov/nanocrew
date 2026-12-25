use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("subagents", |table| {
            table.id();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("group_id").nullable().constrained().cascade_on_delete();
            table.string("conversation_id");
            table.string("name");
            table.timestamps();
            table.index(["nano_id", "id"]);
            table.index(["group_id"]);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table
                .foreign_id("subagent_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
        })
        .await?;

    // Most runs have none, and an index of those would only draw queries away from better ones...
    tx.query("CREATE INDEX runs_of_subagents ON runs (subagent_id) WHERE subagent_id IS NOT NULL")
        .statement()
        .await?;

    Ok(())
}
