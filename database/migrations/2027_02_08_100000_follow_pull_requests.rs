use laravel::db::Transaction;

/// A nano also hears of conflicts, changes a reviewer asked for, and once a pull request is ready to merge. All of
/// that goes by the setting that was only about failed checks.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("coding_workplaces", |table| {
            table.rename_column("fixes_checks", "follows_pulls");
        })
        .await?;

    tx.schema()
        .alter("pull_requests", |table| {
            // The commits it had conflicts at, and was ready to merge at...
            table.string("conflict_head").nullable();
            table.string("ready_head").nullable();
            // Reviews on GitHub that still ask for changes, by someone who may write there...
            table.json("asking_reviews").nullable();
        })
        .await?;

    tx.schema()
        .alter("coding_sessions", |table| {
            // What its nano heard of last...
            table.string("conflict_head").nullable();
            table.big_integer("heard_review").nullable();
            table.boolean("told_ready").default(false);
        })
        .await
}
