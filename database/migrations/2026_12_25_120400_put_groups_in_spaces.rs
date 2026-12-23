use laravel::db::Transaction;

/// Groups belonged to a person. Now they're where their nanos are, and several people may write in one.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Deleting a person would have deleted these. In a space that's shared, they aren't only theirs...
    tx.schema()
        .alter("groups", |table| {
            table.drop_foreign(["user_id"]);
            table.rename_column("user_id", "creator_id");
        })
        .await?;
    tx.schema()
        .alter("groups", |table| {
            table.foreign(["creator_id"]).references("users", ["id"]).restrict_on_delete();
            table.foreign_id("space_id").nullable().constrained().cascade_on_delete();
            table.foreign_id("name_by").nullable().references("users").null_on_delete();
            table.index("space_id");
        })
        .await?;
    tx.schema()
        .alter("group_messages", |table| {
            table.foreign_id("user_id").nullable().constrained().null_on_delete();
        })
        .await?;
    tx.schema()
        .alter("nanos", |table| {
            table.foreign_id("introduction_by").nullable().references("users").null_on_delete();
        })
        .await?;

    for statement in [
        "UPDATE groups SET name_by = creator_id, space_id = (
            SELECT space_id FROM space_members WHERE user_id = groups.creator_id ORDER BY id LIMIT 1
        )",
        "UPDATE group_messages SET user_id = (SELECT creator_id FROM groups WHERE id = group_messages.group_id)",
        "UPDATE nanos SET introduction_by = creator_id",
    ] {
        tx.query(statement).update().await?;
    }

    tx.schema()
        .alter("groups", |table| {
            table.foreign_id("space_id").change();
        })
        .await
}
