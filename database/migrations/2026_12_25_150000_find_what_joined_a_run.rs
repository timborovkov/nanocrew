use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            table.index(["joined"]);
        })
        .await?;

    // Before this was written down, a message went to the nano's latest run before it...
    db::query!(
        "UPDATE runs SET joined = earlier.id FROM (
            SELECT id AS steered_id, MAX(CASE WHEN status <> 'steered' THEN id END)
                OVER (PARTITION BY nano_id, group_id ORDER BY id) AS id
            FROM runs
        ) AS earlier
        WHERE runs.id = earlier.steered_id AND runs.status = 'steered' AND runs.joined IS NULL"
    )
    .update()
    .await?;

    Ok(())
}
