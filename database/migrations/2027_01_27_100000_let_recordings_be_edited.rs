use laravel::db::Transaction;

/// A video that a nano edited is of no screen in particular.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("recordings", |table| {
            table.string("screen").nullable().change();
            table.big_integer("seconds").nullable().change();
        })
        .await
}
