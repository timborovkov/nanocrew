use laravel::db::Transaction;

/// Everything there is by now is a page.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("pages", |table| {
            table.string("kind").default("page");
            table.string("language").nullable();
        })
        .await?;

    tx.schema()
        .alter("page_revisions", |table| {
            table.long_text("source").nullable();
        })
        .await
}
