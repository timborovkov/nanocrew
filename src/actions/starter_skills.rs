use laravel::db;
use serde::Serialize;

use super::skills::Contents;

/// A skill that comes with the server. Nobody has one until they add it, and from then on it's theirs
/// like any other.
struct Starter {
    name: &'static str,
    description: &'static str,
    steps: &'static str,
}

const STARTERS: [Starter; 5] = [
    Starter {
        name: "weekly-report",
        description: "When your owner asks what happened this week, or wants a weekly report or status update.",
        steps: include_str!("starter_skills/weekly-report.md"),
    },
    Starter {
        name: "website-check",
        description: "When your owner wants to know whether a website works, or what is wrong with it.",
        steps: include_str!("starter_skills/website-check.md"),
    },
    Starter {
        name: "research-summary",
        description: "When your owner wants something looked up and summed up, or options compared, with sources.",
        steps: include_str!("starter_skills/research-summary.md"),
    },
    Starter {
        name: "plan-check",
        description: "When your owner wants questions about a plan, an idea or a decision before they go ahead.",
        steps: include_str!("starter_skills/plan-check.md"),
    },
    Starter {
        name: "meeting-notes",
        description: "When your owner sends notes or a transcript of a meeting and wants the decisions and tasks.",
        steps: include_str!("starter_skills/meeting-notes.md"),
    },
];

/// A starter skill to look at.
#[derive(Serialize)]
pub struct Offer {
    name: &'static str,
    description: &'static str,
}

/// The starter skills to offer someone: all but those whose name they already use.
pub async fn offers(user_id: u64) -> laravel::Result<Vec<Offer>> {
    let names: Vec<String> = db::table("skills")
        .filter(db::col("user_id").eq(user_id))
        .pluck("name")
        .await?;

    Ok(STARTERS
        .iter()
        .filter(|starter| !names.iter().any(|name| name == starter.name))
        .map(|starter| Offer {
            name: starter.name,
            description: starter.description,
        })
        .collect())
}

pub fn find(name: &str) -> Option<Contents> {
    let starter = STARTERS.iter().find(|starter| starter.name == name)?;

    Contents::read(starter.name, starter.description, starter.steps, Vec::new()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::hidden::has_hidden;

    #[test]
    fn every_starter_is_a_skill_as_it_stands() {
        for starter in &STARTERS {
            let contents = find(starter.name).expect("a skill");

            assert_eq!(contents.name, starter.name);
            assert_eq!(contents.description, starter.description);
            assert_eq!(contents.steps, starter.steps.trim());
            assert!(!has_hidden(starter.steps), "{}", starter.name);
        }
    }
}
