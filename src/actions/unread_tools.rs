//! The connected tools that runs were told about before their owner had looked at them. What those
//! say about themselves counts as outside content until their owner does.

use std::collections::HashSet;

use laravel::db;

use crate::models::{McpTool, Nano, Run, Trigger};

/// Note that a run is told about tools. It doesn't count if their owner looked at them meanwhile.
pub async fn tell(nano: &Nano, run_id: u64, tools: &[&McpTool]) -> laravel::Result<()> {
    let nano_id = nano.id;

    for tool in tools {
        let (tool_id, fingerprint) = (tool.id, tool.fingerprint.as_str());

        db::query!(
            "INSERT INTO unread_tools (nano_id, run_id, mcp_tool_id, fingerprint, repeated)
            SELECT {nano_id}, {run_id}, {tool_id}, {fingerprint}, 0 WHERE NOT EXISTS (
                SELECT 1 FROM mcp_tools WHERE id = {tool_id} AND approved_fingerprint = {fingerprint}
            )
            ON CONFLICT (run_id, mcp_tool_id, fingerprint) DO UPDATE SET repeated = 0"
        )
        .update()
        .await?;
    }

    Ok(())
}

/// Note that a run may repeat what tools say that it was never told about itself, because it can
/// see runs that were. Copies go when their tool is looked at, just like the first ones.
///
/// A routine's run doesn't copy from copies, or runs would keep passing them on. That's the same as
/// for other outside content, see `history::note_outside`.
pub async fn carry_over(run: &Run, in_sight: &[u64]) -> laravel::Result<()> {
    let (run_id, nano_id) = (run.id, run.nano_id);
    let in_sight = serde_json::to_string(in_sight)?;
    let only_first = run.trigger == Trigger::Routine;

    db::query!(
        "INSERT OR IGNORE INTO unread_tools (nano_id, run_id, mcp_tool_id, fingerprint, repeated)
        SELECT nano_id, {run_id}, mcp_tool_id, fingerprint, 1 FROM unread_tools
        WHERE nano_id = {nano_id} AND run_id IN (SELECT value FROM json_each({in_sight}))
        AND NOT (repeated AND {only_first})"
    )
    .update()
    .await?;

    Ok(())
}

/// The runs of a nano that were told about a tool that its owner still hasn't looked at.
pub async fn runs(nano: &Nano) -> laravel::Result<HashSet<u64>> {
    let runs: Vec<u64> = db::table("unread_tools")
        .filter(db::col("nano_id").eq(nano.id))
        .pluck("run_id")
        .await?;

    Ok(runs.into_iter().collect())
}

/// Its owner looked at a tool. Call it in the transaction that notes so.
pub async fn forget(tool_id: u64, fingerprint: &str) -> laravel::Result<()> {
    db::table("unread_tools")
        .filter(db::col("mcp_tool_id").eq(tool_id))
        .filter(db::col("fingerprint").eq(fingerprint))
        .delete()
        .await?;

    Ok(())
}
