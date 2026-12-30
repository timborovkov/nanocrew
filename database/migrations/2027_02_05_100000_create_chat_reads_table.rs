use laravel::db::Transaction;
use laravel::time::Timestamp;

/// Until when each person has read each chat.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // A nano or a group, and never both...
    tx.schema()
        .create("chat_reads", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").nullable().constrained().cascade_on_delete();
            table.foreign_id("group_id").nullable().constrained().cascade_on_delete();
            table.timestamp("read_at");
            table.timestamps();
            table.unique(["user_id", "nano_id"]);
            table.unique(["user_id", "group_id"]);
            table.index("nano_id");
            table.index("group_id");
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.timestamp("news_at").nullable();
            table.index(["user_id", "news_at"]);
        })
        .await?;

    // Or every chat there is would be unread after the update...
    let now = Timestamp::from(laravel::now());

    for statement in [
        "INSERT INTO chat_reads (user_id, nano_id, read_at, created_at, updated_at)
        SELECT space_members.user_id, nanos.id, ?1, ?1, ?1
        FROM nanos JOIN space_members ON space_members.space_id = nanos.space_id",
        "INSERT INTO chat_reads (user_id, group_id, read_at, created_at, updated_at)
        SELECT space_members.user_id, groups.id, ?1, ?1, ?1
        FROM groups JOIN space_members ON space_members.space_id = groups.space_id",
    ] {
        tx.query(statement).bind(now).update().await?;
    }

    Ok(())
}
