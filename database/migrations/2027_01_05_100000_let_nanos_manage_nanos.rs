use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("nanos", |table| {
            table.boolean("manages").default(true);
            table.string("written_by_nano").nullable();
            table.string("made_for").nullable();
        })
        .await?;

    tx.schema()
        .alter("exchanges", |table| {
            table.boolean("awaits_answer").default(true);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.string("limit_note").nullable();
        })
        .await
}
