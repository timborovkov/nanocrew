use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.timestamp("welcomed_at").nullable();
            table.timestamp("setup_ended_at").nullable();
        })
        .await?;

    // Whoever is here already knows their way around...
    tx.query("UPDATE users SET welcomed_at = created_at, setup_ended_at = created_at")
        .update()
        .await?;

    // Every page asks whether someone ever got an answer, until they put their list away...
    tx.query(
        "CREATE INDEX answered_runs ON runs (user_id)
        WHERE status = 'completed' AND trigger IN ('message', 'mail', 'sms', 'group')",
    )
    .statement()
    .await?;

    Ok(())
}
