use laravel::db::Transaction;

/// Until now a run always belonged to the owner of its nano.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            table.foreign_id("user_id").nullable().constrained();
        })
        .await?;

    tx.query("UPDATE runs SET user_id = (SELECT nanos.user_id FROM nanos WHERE nanos.id = runs.nano_id)")
        .update()
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.foreign_id("user_id").change();
        })
        .await
}
