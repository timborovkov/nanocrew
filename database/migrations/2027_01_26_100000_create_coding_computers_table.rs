use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("coding_computers", |table| {
            table.id();
            // One for each person, for all of their nanos...
            table.foreign_id("user_id").unique().constrained().cascade_on_delete();
            table.string("sandbox").unique();
            // What Claude Code said the last time someone could have changed it...
            table.boolean("signed_in").default(false);
            table.timestamps();
        })
        .await
}
