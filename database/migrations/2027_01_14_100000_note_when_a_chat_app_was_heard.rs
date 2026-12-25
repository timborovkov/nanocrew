use laravel::db::Transaction;

/// WhatsApp calls us, which someone has to set up at Meta. This says whether that worked.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("chat_apps", |table| {
            table.timestamp("heard_at").nullable();
        })
        .await
}
