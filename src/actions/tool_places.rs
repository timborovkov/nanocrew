//! Shares the room a run has for tools between the servers its nano may use.

use crate::models::McpTool;

/// The most tools a run gets from connections. Providers take about 128 in all, and a model picks
/// worse the more it has.
pub const MAX_TOOLS: usize = 100;

/// How much text those tools may be in all. It goes along each time a run calls the model.
pub const MAX_BYTES: usize = 128 * 1024;

/// Say which tools get a place, for each server's list of tools.
///
/// The next place always goes to the server that has used the least of the room so far, so a big
/// one can't push out the others.
pub fn share_out(servers: &[Vec<McpTool>]) -> Vec<Vec<bool>> {
    let mut places: Vec<Vec<bool>> = servers.iter().map(|tools| Vec::with_capacity(tools.len())).collect();
    let mut used = vec![(0, 0); servers.len()];
    let (mut count, mut bytes) = (0, 0);

    while let Some(next) = (0..servers.len())
        .filter(|index| places[*index].len() < servers[*index].len())
        .min_by_key(|index| share(used[*index]))
    {
        let size = size(&servers[next][places[next].len()]);
        let fits = count < MAX_TOOLS && bytes + size <= MAX_BYTES;

        if fits {
            count += 1;
            bytes += size;
            used[next].0 += 1;
            used[next].1 += size;
        }

        places[next].push(fits);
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
