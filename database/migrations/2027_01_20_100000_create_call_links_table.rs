use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("call_settings", |table| {
            table.boolean("answers").default(false);
        })
        .await?;

    // One phone per person, which reaches one of their nanos...
    tx.schema()
        .create("call_links", |table| {
            table.id();
            table.foreign_id("user_id").unique().constrained().cascade_on_delete();
            table.foreign_id("nano_id").nullable().constrained().null_on_delete();
            // Two people can share a phone, and their codes tell them apart...
            table.string("number").index();
            table.text("encrypted_code");
            table.integer("wrong");
            table.timestamps();
        })
        .await
}
