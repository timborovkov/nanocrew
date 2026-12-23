use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("skills", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table
                .foreign_id("author_id")
                .nullable()
                .references("nanos")
                .null_on_delete();
            table.string("name");
            table.text("description");
            table.text("steps");
            table.boolean("all_nanos");
            table.boolean("active").default(true);
            table.boolean("unchecked").default(false);
            table.string("repository").nullable();
            table.string("branch").nullable();
            table.string("folder").length(1024).nullable();
            table.string("revision").nullable();
            table.timestamps();
            table.unique(["user_id", "name"]);
        })
        .await?;

    tx.schema()
        .create("skill_files", |table| {
            table.id();
            table.foreign_id("skill_id").constrained().cascade_on_delete();
            table.string("path").length(1024);
            table.text("content");
            table.unique(["skill_id", "path"]);
        })
        .await?;

    tx.schema()
        .create("nano_skill", |table| {
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("skill_id").constrained().cascade_on_delete();
            table.unique(["nano_id", "skill_id"]);
        })
        .await
}
