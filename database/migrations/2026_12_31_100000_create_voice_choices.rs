use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Without a row, whatever they connected listens...
    tx.schema()
        .create("voice_choices", |table| {
            table.id();
            table.foreign_id("user_id").unique().constrained().cascade_on_delete();
            table.string("listens");
            // Not a foreign key, because it's cleared together with the model...
            table.big_integer("listen_connection_id").unsigned().nullable();
            table.string("listen_model").nullable();
            table.string("told").nullable();
            table.boolean("sends_at_once").default(false);
            table.timestamps();
        })
        .await?;

    // Dictating is for whoever speaks, before any nano gets a word of it. And sound has a length
    // instead of tokens...
    tx.schema()
        .alter("usage_records", |table| {
            table.big_integer("nano_id").unsigned().nullable().change();
            table.integer("seconds").unsigned().nullable();
        })
        .await
}
