use laravel::db::Transaction;

/// A routine can look with a command whether there's anything to do, and wait for something that happens once.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("routines", |table| {
            table.text("check_command").nullable();
            table.boolean("check_after_outside").default(false);
            table.timestamp("wait_until").nullable();
            table.boolean("wait_over").default(false);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.string("checked").nullable();
            table.text("check_said").nullable();
            table.string("wait").nullable();
        })
        .await
}
