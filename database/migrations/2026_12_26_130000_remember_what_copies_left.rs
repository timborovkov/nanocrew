use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("computers", |table| {
            table.boolean("may_have_left").default(false);
        })
        .await?;

    // Copies that were cut off before this was remembered...
    db::query!("UPDATE computers SET may_have_left = true WHERE bring_problem LIKE 'The server stopped before%'")
        .statement()
        .await?;

    Ok(())
}
