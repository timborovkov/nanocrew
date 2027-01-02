use laravel::db::{self, Transaction};

/// More chats with one nano. The one it has stays where it is, as its main chat: nothing is written for it here, and
/// wherever the new column is empty, it's that one or a group, as before.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("side_chats", |table| {
            table.id();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").nullable().constrained().null_on_delete();
            table.string("title").default("");
            table.string("conversation_id").unique();
            table.timestamp("used_at").nullable();
            table.timestamps();
            table.index(["nano_id", "used_at"]);
            table.index("user_id");
        })
        .await?;

    for name in [
        "runs",
        "subagents",
        "questions",
        "queued_messages",
        "awaited_commands",
        "coding_sessions",
    ] {
        tx.schema()
            .alter(name, |table| {
                table
                    .foreign_id("side_chat_id")
                    .nullable()
                    .constrained()
                    .cascade_on_delete();
            })
            .await?;
    }

    tx.schema()
        .alter("chat_reads", |table| {
            table
                .foreign_id("side_chat_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
            table.unique(["user_id", "side_chat_id"]);
        })
        .await?;

    // These are also someone else's, and stay when the chat goes...
    for name in ["exchanges", "own_commands", "mails_sent"] {
        tx.schema()
            .alter(name, |table| {
                table
                    .foreign_id("side_chat_id")
                    .nullable()
                    .constrained()
                    .null_on_delete();
            })
            .await?;
    }

    // Almost nothing is in one, and an index of the rest would draw queries about the other chats away from better ones...
    for name in [
        "runs",
        "subagents",
        "questions",
        "queued_messages",
        "awaited_commands",
        "coding_sessions",
        "chat_reads",
        "exchanges",
        "own_commands",
        "mails_sent",
    ] {
        tx.query(db::AssertSqlSafe(format!(
            "CREATE INDEX {name}_in_side_chats ON {name} (side_chat_id) WHERE side_chat_id IS NOT NULL"
        )))
        .statement()
        .await?;
    }

    Ok(())
}
