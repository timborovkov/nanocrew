use laravel::db::Transaction;

/// Until now an artifact was pinned for everyone in its space. What was pinned stays so for whoever hired its nano,
/// behind their other pins.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("pins", |table| {
            table.foreign_id("page_id").nullable().constrained().cascade_on_delete();
        })
        .await?;
    tx.schema()
        .alter("pins", |table| {
            table.unique(["user_id", "page_id"]);
            table.index("page_id");
        })
        .await?;

    tx.query(
        "INSERT INTO pins (user_id, page_id, position, created_at, updated_at)
            SELECT nanos.creator_id, pages.id,
                COALESCE((SELECT MAX(position) FROM pins WHERE pins.user_id = nanos.creator_id), 0)
                    + ROW_NUMBER() OVER (PARTITION BY nanos.creator_id ORDER BY pages.saved_at DESC, pages.id DESC),
                CURRENT_TIMESTAMP, CURRENT_TIMESTAMP
            FROM pages JOIN nanos ON nanos.id = pages.nano_id
            WHERE pages.pinned",
    )
    .insert()
    .await?;

    tx.schema()
        .alter("pages", |table| {
            table.drop_column("pinned");
        })
        .await
}
