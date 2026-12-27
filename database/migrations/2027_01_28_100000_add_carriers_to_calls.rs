use laravel::db::Transaction;

/// Calls went through Twilio alone until now.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("call_settings", |table| {
            table.string("carrier").default("twilio");
            table.string("application").nullable();
            table.string("public_key").nullable();
        })
        .await?;
    tx.schema()
        .alter("phone_calls", |table| {
            table.string("carrier").default("twilio");
        })
        .await
}
