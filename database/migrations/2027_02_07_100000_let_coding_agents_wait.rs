use laravel::db::Transaction;

/// What a coding agent gets to do once there's room for it.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("coding_sessions", |table| {
            table.json("waiting").nullable();
        })
        .await
}
