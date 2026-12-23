use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("records", |table| {
            table.string("form_key").nullable();
            table.string("imported_in").nullable();
            table.string("deleted_in").nullable();
            // SQLite counts every empty one as another...
            table.unique(["list_id", "form_key"]);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.integer("changed_records").default(0);
        })
        .await
}
