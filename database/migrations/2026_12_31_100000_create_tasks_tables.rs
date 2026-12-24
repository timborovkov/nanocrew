use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("spaces", |table| {
            table.integer("made_tasks").default(0);
        })
        .await?;

    tx.schema()
        .create("tasks", |table| {
            table.id();
            table.foreign_id("space_id").constrained().cascade_on_delete();
            table.integer("number");
            table.string("title");
            table.json("title_by");
            table.text("description");
            table.json("description_by");
            table.string("status");
            table.string("priority");
            table.date("due_on").nullable();
            table.foreign_id("maker_id").references("users").restrict_on_delete();
            table
                .foreign_id("doer_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table
                .foreign_id("doer_nano_id")
                .nullable()
                .references("nanos")
                .null_on_delete();
            table.string("doer_name").nullable();
            table.timestamp("moved_at");
            table.integer("version");
            table.timestamp("deleted_at").nullable();
            table.string("form_key").nullable();
            table.timestamps();
            table.unique(["space_id", "number"]);
            // SQLite counts every empty one as another...
            table.unique(["space_id", "form_key"]);
            table.index(["space_id", "deleted_at", "status"]);
        })
        .await?;

    tx.schema()
        .create("task_comments", |table| {
            table.id();
            table.foreign_id("task_id").constrained().cascade_on_delete();
            table.text("text");
            table.json("by");
            table.string("form_key").nullable();
            table.timestamps();
            table.unique(["task_id", "form_key"]);
        })
        .await?;

    tx.schema()
        .create("task_changes", |table| {
            table.id();
            table.foreign_id("task_id").constrained().cascade_on_delete();
            table.string("part");
            table.text("before").nullable();
            table.text("after").nullable();
            table.string("before_doer").nullable();
            table.string("after_doer").nullable();
            table.json("by").nullable();
            table.text("note").nullable();
            table.timestamps();
            table.index("task_id");
        })
        .await
}
