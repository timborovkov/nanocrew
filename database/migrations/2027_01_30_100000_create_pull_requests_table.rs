use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("pull_requests", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("run_id").nullable().constrained().null_on_delete();
            table.string("call_id").nullable();
            table.string("address").length(500);
            table.string("repository").length(300);
            table.integer("number").unsigned();
            table.string("title").length(300).default("");
            table.string("state").nullable();
            table.string("checks").nullable();
            table.string("review").nullable();
            table.boolean("conflicts").default(false);
            table.integer("additions").unsigned().default(0);
            table.integer("deletions").unsigned().default(0);
            table.integer("files").unsigned().default(0);
            table.string("head").nullable();
            table.string("branch").default("");
            table.string("into_branch").default("");
            table.timestamp("next_look_at").nullable().index();
            table.timestamp("changed_at");
            table.timestamps();
            table.unique(["user_id", "nano_id", "address"]);
        })
        .await
}
