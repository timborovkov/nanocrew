use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("nano_choices", |table| {
            table.string("notify").nullable();
        })
        .await?;

    // Until now a nano had one person, who chose for it...
    tx.query(
        "INSERT INTO nano_choices (user_id, nano_id, notify, created_at, updated_at)
        SELECT creator_id, id, notify, updated_at, updated_at FROM nanos WHERE notify != 'everything'
        ON CONFLICT (user_id, nano_id) DO UPDATE SET notify = excluded.notify",
    )
    .update()
    .await?;

    tx.schema()
        .alter("nanos", |table| {
            table.drop_column("notify");
        })
        .await
}
