use laravel::db::{self, Transaction};

/// Subagents take the place of helpers, which lived inside one tool call. The old ones keep their ids, so the
/// chats that mention them still show them.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("subagents", |table| {
            table.foreign_id("run_id").nullable().constrained().null_on_delete();
            table.string("call_id").default("");
            table.string("chain").default("");
            table.string("kind").default("general");
            table.text("task").default("");
            table.string("outcome").nullable();
            table.text("result").nullable();
            table.text("error").nullable();
            table.json("mark").nullable();
            table.big_integer("exchange_id").nullable();
            table.big_integer("reported_in").nullable();
            table.boolean("quiet").default(false);
            table.timestamp("began_at").nullable();
            table.timestamp("ended_at").nullable();
        })
        .await?;

    tx.schema()
        .alter("subagents", |table| {
            table.index(["run_id"]);
            table.index(["chain"]);
        })
        .await?;

    // One that was at work can't go on, because what it had said was never saved. All they said counts as outside
    // content, as it did...
    db::query!(
        "INSERT INTO subagents (id, nano_id, user_id, group_id, conversation_id, name, run_id, call_id, chain, task,
            outcome, result, error, mark, exchange_id, reported_in, ended_at, created_at, updated_at)
        SELECT helpers.id, runs.nano_id, runs.user_id, runs.group_id, 'helper-' || helpers.id, helpers.name, runs.id,
            helpers.call_id, runs.chain, helpers.task,
            CASE helpers.status WHEN 'running' THEN 'stopped' ELSE helpers.status END,
            CASE WHEN helpers.status IN ('done', 'unfinished') THEN helpers.result END,
            CASE helpers.status WHEN 'failed' THEN helpers.result END,
            json_object('outside_since', strftime('%Y-%m-%dT%H:%M:%SZ', helpers.updated_at), 'tools', json_array()),
            runs.exchange_id, runs.id, helpers.updated_at, helpers.created_at, helpers.updated_at
        FROM helpers JOIN runs ON runs.id = helpers.run_id"
    )
    .update()
    .await?;

    // A rule about splitting off work is about giving it to a subagent now...
    db::query!(
        "UPDATE OR IGNORE approval_rules SET value = 'start_subagent' WHERE kind = 'tool' AND value = 'split_off'"
    )
    .update()
    .await?;
    db::query!("DELETE FROM approval_rules WHERE kind = 'tool' AND value = 'split_off'")
        .delete()
        .await?;

    tx.schema().drop("helpers").await
}
