use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("voice_choices", |table| {
            // Not a foreign key, because it's cleared together with the model...
            table.big_integer("live_connection_id").unsigned().nullable();
            table.string("live_model").nullable();
            table.string("live_told").nullable();
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.text("talk").nullable();
        })
        .await
}
