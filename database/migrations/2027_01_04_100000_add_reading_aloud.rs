use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("voice_choices", |table| {
            table.string("speaks").default("model");
            // Not a foreign key, because it's cleared together with the model...
            table.big_integer("speak_connection_id").unsigned().nullable();
            table.string("speak_model").nullable();
            table.string("speak_voice").nullable();
            table.string("speak_voice_model").nullable();
            table.string("device_voice").nullable();
            table.string("speaks_told").nullable();
        })
        .await?;

    tx.schema()
        .alter("nano_choices", |table| {
            table.string("voice").nullable();
            table.string("voice_model").nullable();
            table.boolean("reads_aloud").default(false);
        })
        .await?;

    tx.schema()
        .alter("usage_records", |table| {
            table.integer("characters").unsigned().nullable();
        })
        .await
}
