use laravel::db::Transaction;

/// A nano hears when the checks of a coding agent's pull request fail, where its owner wants that.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("coding_workplaces", |table| {
            table.boolean("fixes_checks").default(false);
        })
        .await?;

    tx.schema()
        .alter("coding_sessions", |table| {
            // The one whose checks its nano hears about...
            table
                .foreign_id("pull_request_id")
                .nullable()
                .constrained()
                .null_on_delete();
            // How often it heard that they failed, and for which commit last...
            table.integer("failures").default(0);
            table.string("failed_head").nullable();
        })
        .await
}
