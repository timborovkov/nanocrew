//! How much a nano reads before anyone wrote anything. It pays for that in every step.

use app::actions::approvals::Gate;
use app::ai::{Abilities, NanoAgent, room};
use app::models::{Nano, User};
use app::services::sandbox::Browser;
use laravel::ai::Agent;
use laravel::testing::prelude::*;

/// In characters, for a nano with a browser, without a team or connected apps.
const MOST_INSTRUCTIONS: usize = 5_500;
/// In tokens, about, with what each one takes.
const MOST_TOOLS: usize = 21_000;

/// Whoever gets here with something new says it once, where it's needed: how to use a tool in its own description,
/// and only what's about several of them in the instructions.
#[laravel::test]
async fn what_a_nano_always_reads_stays_short(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let agent = NanoAgent::new(nano, Gate::new(&user), Browser::Ready).with_abilities(Abilities::default());

    let instructions = agent.instructions().len();
    assert!(instructions <= MOST_INSTRUCTIONS, "{instructions} characters");

    let mut sizes: Vec<_> = agent
        .tools()
        .as_slice()
        .iter()
        .map(|tool| (room::of_tool(&tool.definition()), tool.name().to_owned()))
        .collect();
    sizes.sort_unstable_by(|one, other| other.cmp(one));
    let tools: usize = sizes.iter().map(|(size, _)| size).sum();
    assert!(tools <= MOST_TOOLS, "{tools} tokens: {sizes:?}");

    Ok(())
}
