use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("lists", |table| {
            table.id();
            table.foreign_id("space_id").constrained().cascade_on_delete();
            table.foreign_id("maker_id").references("users").restrict_on_delete();
            table.foreign_id("writer_id").references("users").restrict_on_delete();
            table.string("name");
            table.json("fields");
            table.integer("made_fields");
            table.boolean("outside").default(false);
            table.timestamps();
            table.index("space_id");
        })
        .await?;

    tx.schema()
        .create("records", |table| {
            table.id();
            table.foreign_id("list_id").constrained().cascade_on_delete();
            table.foreign_id("writer_id").references("users").restrict_on_delete();
            table.json("values");
            table.integer("version");
            table.boolean("outside").default(false);
            table.timestamp("deleted_at").nullable();
            table.timestamps();
            table.index(["list_id", "deleted_at"]);
        })
        .await
}
