//! The connected tools that runs were told about before their owner had looked at them. What those
//! say about themselves counts as outside content until their owner does.

use std::collections::HashSet;

use laravel::db;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{McpTool, Nano, Run, Trigger};

/// One version of a tool that its owner hasn't looked at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, db::FromRow)]
pub struct UnreadTool {
    mcp_tool_id: u64,
    fingerprint: String,
    /// When the first nano was told about it.
    told_at: Timestamp,
}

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
            ON CONFLICT (run_id, mcp_tool_id, fingerprint) DO UPDATE SET repeated = 0, told_at = NULL"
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
        "INSERT OR IGNORE INTO unread_tools (nano_id, run_id, mcp_tool_id, fingerprint, repeated, told_at)
        SELECT {nano_id}, {run_id}, mcp_tool_id, fingerprint, 1, MAX(COALESCE(told_at, runs.created_at))
        FROM unread_tools JOIN runs ON runs.id = run_id
        WHERE run_id IN (SELECT value FROM json_each({in_sight}))
        AND NOT (repeated AND {only_first})
        GROUP BY mcp_tool_id, fingerprint"
    )
    .update()
    .await?;

    Ok(())
}

/// The tools that a nano's words may repeat something of: those the runs it can see were told about.
/// What they only heard of ends like any other mark, see `marks`.
pub async fn in_sight(
    in_sight: &HashSet<u64>,
    same_request: &HashSet<u64>,
    repeats_since: Timestamp,
) -> laravel::Result<Vec<UnreadTool>> {
    let (in_sight, same_request) = (serde_json::to_string(in_sight)?, serde_json::to_string(same_request)?);

    db::query!(
        "SELECT mcp_tool_id, fingerprint, MAX(COALESCE(told_at, runs.created_at)) AS told_at
        FROM json_each({in_sight}) AS seen CROSS JOIN runs ON runs.id = seen.value
        CROSS JOIN unread_tools ON run_id = runs.id
        WHERE COALESCE(told_at, runs.created_at) >= {repeats_since} OR NOT repeated AND (
            told_at IS NULL OR run_id IN (SELECT value FROM json_each({same_request}))
        )
        GROUP BY mcp_tool_id, fingerprint ORDER BY mcp_tool_id, fingerprint"
    )
    .select_as()
    .await
}

/// Note that a run's message comes from another nano that knew about tools.
pub async fn pass_on(run: &Run, tools: &[UnreadTool]) -> laravel::Result<()> {
    let (run_id, nano_id) = (run.id, run.nano_id);

    for UnreadTool {
        mcp_tool_id,
        fingerprint,
        told_at,
    } in tools
    {
        // One it was told about itself has no time, and nothing changes that...
        db::query!(
            "INSERT INTO unread_tools (nano_id, run_id, mcp_tool_id, fingerprint, repeated, told_at)
            SELECT {nano_id}, {run_id}, {mcp_tool_id}, {fingerprint}, 0, {told_at} WHERE NOT EXISTS (
                SELECT 1 FROM mcp_tools WHERE id = {mcp_tool_id} AND approved_fingerprint = {fingerprint}
            )
            ON CONFLICT (run_id, mcp_tool_id, fingerprint) DO UPDATE SET repeated = 0,
                told_at = MAX(told_at, excluded.told_at)"
        )
        .update()
        .await?;
    }

    Ok(())
}

/// Whether any of these runs was told about a tool that its owner still hasn't looked at.
///
/// Pass only runs the nano can see. All it ever had would be too many for one query.
pub async fn were_told(runs: &[u64]) -> laravel::Result<bool> {
    db::table("unread_tools")
        .filter(db::col("run_id").is_in(runs.iter().copied()))
        .exists()
        .await
}

pub async fn was_told(run_id: u64) -> laravel::Result<bool> {
    db::table("unread_tools")
        .filter(db::col("run_id").eq(run_id))
        .exists()
        .await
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
