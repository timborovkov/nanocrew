use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for table in ["runs", "queued_messages", "group_messages"] {
        tx.schema()
            .alter(table, |table| {
                table.json("replies").default("[]");
            })
            .await?;
    }

    // Until now each answered one message, with all it said...
    for convert in [
        "UPDATE runs SET replies = json_array(json_object('key', reply_to, 'part', NULL, 'at', 0))
        WHERE reply_to IS NOT NULL",
        "UPDATE queued_messages SET replies = json_array(json_object('key', reply_to, 'part', NULL, 'at', 0))
        WHERE reply_to IS NOT NULL",
    ] {
        tx.query(convert).update().await?;
    }

    for table in ["runs", "queued_messages"] {
        tx.schema()
            .alter(table, |table| {
                table.drop_column("reply_to");
            })
            .await?;
    }

    tx.schema()
        .alter("goals", |table| {
            table
                .foreign_id("asked_in")
                .nullable()
                .references("runs")
                .null_on_delete();
        })
        .await
}
