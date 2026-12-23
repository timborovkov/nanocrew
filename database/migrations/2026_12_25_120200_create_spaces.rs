use laravel::db::Transaction;

/// Nanos and memories belonged to a person. Now they belong to a space, and everyone starts with
/// one of their own that holds what they had.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("spaces", |table| {
            table.id();
            table.string("name");
            table.timestamp("deleted_at").nullable();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("space_members", |table| {
            table.id();
            table.foreign_id("space_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("role");
            table.timestamps();
            table.unique(["space_id", "user_id"]);
            table.index("user_id");
        })
        .await?;
    tx.schema()
        .alter("users", |table| {
            table.foreign_id("space_id").nullable().constrained().null_on_delete();
        })
        .await?;

    // Each space gets its person's id, so what they had is easy to find a place for...
    for statement in [
        "INSERT INTO spaces (id, name, created_at, updated_at)
        SELECT id, substr(name, 1, 50) || '''s space', created_at, created_at FROM users",
        "INSERT INTO space_members (space_id, user_id, role, created_at, updated_at)
        SELECT id, id, 'owner', created_at, created_at FROM users",
    ] {
        tx.query(statement).update().await?;
    }

    // Deleting a person would have deleted these. In a space that's shared, they aren't only theirs...
    tx.schema()
        .alter("nanos", |table| {
            table.drop_foreign(["user_id"]);
            table.rename_column("user_id", "creator_id");
        })
        .await?;
    tx.schema()
        .alter("nanos", |table| {
            table.foreign(["creator_id"]).references("users", ["id"]).restrict_on_delete();
            table.foreign_id("space_id").nullable().constrained().restrict_on_delete();
            for written_by in ["name_by", "role_by", "job_by"] {
                table.foreign_id(written_by).nullable().references("users").null_on_delete();
            }
            table.index("space_id");
        })
        .await?;
    tx.schema()
        .alter("memories", |table| {
            table.drop_index(["user_id", "nano_id", "id"]);
            table.drop_foreign(["user_id"]);
            table.rename_column("user_id", "writer_id");
        })
        .await?;
    tx.schema()
        .alter("memories", |table| {
            table.foreign(["writer_id"]).references("users", ["id"]).restrict_on_delete();
            table.foreign_id("space_id").nullable().constrained().restrict_on_delete();
            table.index(["space_id", "nano_id", "id"]);
        })
        .await?;

    // Pages are where their nano is...
    tx.schema()
        .alter("pages", |table| {
            table.drop_index(["user_id"]);
            table.drop_foreign(["user_id"]);
        })
        .await?;
    tx.schema()
        .alter("pages", |table| {
            table.drop_column("user_id");
        })
        .await?;

    for statement in [
        "UPDATE nanos SET space_id = creator_id, name_by = creator_id, role_by = creator_id, job_by = creator_id",
        "UPDATE memories SET space_id = writer_id",
        // The first messages don't say which run they belong to, and a run is what says whose they are...
        "UPDATE agent_conversation_messages SET meta = json_set(COALESCE(meta, '{}'), '$.user_id', nanos.creator_id)
        FROM nanos WHERE nanos.conversation_id = agent_conversation_messages.conversation_id
            AND json_extract(meta, '$.run_id') IS NULL",
    ] {
        tx.query(statement).update().await?;
    }

    for table in ["nanos", "memories"] {
        tx.schema()
            .alter(table, |table| {
                table.foreign_id("space_id").change();
            })
            .await?;
    }

    Ok(())
}
