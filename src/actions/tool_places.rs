//! Shares the room a run has for tools between the servers its nano may use.

use crate::models::McpTool;

/// The most tools a run can use from connections. The model only gets all of them at once if they're few, see
/// `ai::tool_catalog`.
pub const MAX_TOOLS: usize = 500;

/// How much text those tools may be in all.
pub const MAX_BYTES: usize = 1024 * 1024;

/// Say which tools get a place, for each server's list of tools.
///
/// The next place always goes to the server that has used the least of the room so far, so a big
/// one can't push out the others. Tools that `must_stay` go before all others.
pub fn share_out(servers: &[Vec<McpTool>], must_stay: impl Fn(usize, &McpTool) -> bool) -> Vec<Vec<bool>> {
    let mut places: Vec<Vec<bool>> = servers.iter().map(|tools| vec![false; tools.len()]).collect();
    let mut used = vec![(0, 0); servers.len()];
    let mut waiting: Vec<Vec<usize>> = Vec::new();
    let (mut count, mut bytes) = (0, 0);

    let mut give = |server: usize, index: usize, used: &mut Vec<(usize, usize)>| {
        let size = size(&servers[server][index]);

        if count < MAX_TOOLS && bytes + size <= MAX_BYTES {
            count += 1;
            bytes += size;
            used[server].0 += 1;
            used[server].1 += size;
            places[server][index] = true;
        }
    };

    for (server, tools) in servers.iter().enumerate() {
        let (first, others): (Vec<_>, Vec<_>) = (0..tools.len()).partition(|index| must_stay(server, &tools[*index]));

        first.into_iter().for_each(|index| give(server, index, &mut used));
        // The last one is taken first...
        waiting.push(others.into_iter().rev().collect());
    }

    while let Some(next) = (0..servers.len())
        .filter(|server| !waiting[*server].is_empty())
        .min_by_key(|server| share(used[*server]))
    {
        if let Some(index) = waiting[next].pop() {
            give(next, index, &mut used);
        }
    }

    places
}

/// How much of the room a server has used, by count or by size, whichever is more.
fn share((count, bytes): (usize, usize)) -> usize {
    (count * MAX_BYTES).max(bytes * MAX_TOOLS)
}

fn size(tool: &McpTool) -> usize {
    tool.name.len() + tool.description.len() + tool.input_schema.to_string().len()
}
