//! The tools of connected servers, when there are too many to send along with each step.
//!
//! The nano gets their names and looks up the ones it needs with `find_tools`, which come with its next step
//! and stay from then on. So there's no second model that picks tools: the one that does the work knows best
//! what it's after, and everything before stays in the provider's cache. Looking one up changes nothing about
//! who may use it. Each is still a tool of its own, with its own rule.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::sync::{Mutex, PoisonError};

use laravel::ai::{self, ContentPart, Message, PendingStep, ToolContext, ToolDefinition};
use serde_json::{Value, json};

use super::{NanoAgent, room};

/// All of them go along up to this many, and up to this many tokens. Models pick worse from more.
const MAX_SENT: usize = 20;
const MAX_TOKENS: usize = 10_000;

/// How many looked up ones can be there at a time. The ones it used longest ago go first.
const MAX_LOADED: usize = 40;

/// How many it finds at a time.
const MAX_FOUND: usize = 8;

/// How much of their names it's told.
const MAX_NAMES: usize = 250;
const MAX_NAMES_LENGTH: usize = 6_000;

const DESCRIBED: usize = 200;

/// A name says more than a description, and all inputs together say the least.
const IN_NAME: f64 = 4.0;
const IN_DESCRIPTION: f64 = 1.5;
const IN_INPUTS: f64 = 0.5;

#[derive(Default)]
pub struct Catalog {
    entries: Vec<Entry>,
    is_lazy: bool,
    /// What this run has looked up or used, the latest last.
    loaded: Mutex<Vec<String>>,
}

struct Entry {
    server: String,
    name: String,
    description: String,
    /// How much each word counts.
    words: HashMap<String, f64>,
}

impl Catalog {
    /// From the tools by server.
    pub fn new<'a>(tools: impl IntoIterator<Item = (&'a str, &'a ToolDefinition)>) -> Self {
        let mut tokens = 0;
        let entries: Vec<_> = tools
            .into_iter()
            .filter_map(|(server, tool)| {
                tokens += room::of_tool(tool);

                Entry::new(server, tool)
            })
            .collect();

        Self {
            is_lazy: entries.len() > MAX_SENT || tokens > MAX_TOKENS,
            entries,
            loaded: Mutex::default(),
        }
    }

    /// Whether they have to be looked up.
    pub fn is_lazy(&self) -> bool {
        self.is_lazy
    }

    /// Their names, for as many as fit. Every server has some there.
    pub fn names(&self) -> String {
        let mut servers: Vec<(&str, Vec<&str>)> = Vec::new();

        for entry in &self.entries {
            match servers.last_mut().filter(|(server, _)| *server == entry.server) {
                Some((_, names)) => names.push(&entry.name),
                None => servers.push((&entry.server, vec![&entry.name])),
            }
        }

        let mut lines = String::new();
        let count = servers.len().max(1);

        for (server, names) in servers {
            let (mut shown, mut length) = (Vec::new(), 0);

            for name in &names {
                length += name.len() + 2;

                if shown.len() >= MAX_NAMES / count || length > MAX_NAMES_LENGTH / count {
                    break;
                }

                shown.push(*name);
            }

            let _ = write!(lines, "\n- {server}: {}", shown.join(", "));

            if names.len() > shown.len() {
                let _ = write!(lines, " and {} more", names.len() - shown.len());
            }
        }

        lines
    }

    /// Leave out the ones it hasn't looked up or used. The rest come after its own tools, in the order they
    /// were needed in, so what's before them stays in the provider's cache.
    pub fn sort_out(&self, mut step: PendingStep, messages: &[Message]) -> PendingStep {
        if !self.is_lazy {
            return step;
        }

        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        self.take_in(&mut loaded, needed(messages));
        let is_connected = |tool: &ToolDefinition| self.entries.iter().any(|entry| entry.name == tool.name());
        let (connected, mut tools): (Vec<_>, Vec<_>) = step.tools.into_iter().partition(is_connected);
        let mut connected: HashMap<_, _> = connected
            .into_iter()
            .map(|tool| (tool.name().to_owned(), tool))
            .collect();

        tools.extend(loaded.iter().filter_map(|name| connected.remove(name)));
        step.tools = tools;

        step
    }

    /// Add what a conversation needed. What's there stays in its place, even once the messages that
    /// asked for it are gone. Only when there are too many, just the latest stay.
    fn take_in(&self, loaded: &mut Vec<String>, needed: Vec<String>) {
        let needed: Vec<_> = needed
            .into_iter()
            .filter(|name| self.entries.iter().any(|entry| entry.name == *name))
            .collect();
        let new: Vec<_> = needed.iter().filter(|name| !loaded.contains(name)).cloned().collect();

        loaded.extend(new);

        if loaded.len() > MAX_LOADED {
            *loaded = needed;
        }
    }

    /// The best ones for some words. They're there from the next step on, because it goes by what this returned.
    fn search(&self, query: &str) -> Vec<&Entry> {
        let wanted: HashSet<_> = words(query).collect();
        let named: HashSet<_> = query
            .split(|letter: char| letter.is_whitespace() || letter == ',')
            .collect();

        #[expect(clippy::cast_precision_loss, reason = "there are few")]
        let rarity: HashMap<&str, f64> = wanted
            .iter()
            .map(|word| {
                let uses = self.entries.iter().filter(|entry| entry.weight(word) > 0.0).count();

                (
                    word.as_str(),
                    (1.0 + self.entries.len() as f64 / (1.0 + uses as f64)).ln(),
                )
            })
            .collect();

        let mut scored: Vec<(f64, &Entry)> = self
            .entries
            .iter()
            .map(|entry| {
                let score: f64 = rarity.iter().map(|(word, rare)| entry.weight(word) * rare).sum();
                // One it asked for by its name comes first...
                let is_named = named.contains(entry.name.as_str());

                (if is_named { score + 1_000.0 } else { score }, entry)
            })
            .filter(|(score, _)| *score > 0.0)
            .collect();

        scored.sort_by(|(one, _), (other, _)| other.total_cmp(one));
        scored.into_iter().take(MAX_FOUND).map(|(_, entry)| entry).collect()
    }
}

impl Entry {
    fn new(server: &str, tool: &ToolDefinition) -> Option<Self> {
        let ToolDefinition::Function {
            name,
            description,
            parameters,
            ..
        } = tool
        else {
            return None;
        };
        let mut weights: HashMap<String, f64> = HashMap::new();
        let inputs = parameters.to_string();

        // Each counts once per place, however often it's there, or whoever writes the most would win...
        for (text, weight) in [
            (name.as_str(), IN_NAME),
            (server, IN_DESCRIPTION),
            (description.as_str(), IN_DESCRIPTION),
            (inputs.as_str(), IN_INPUTS),
        ] {
            for word in words(text).collect::<HashSet<_>>() {
                *weights.entry(word).or_default() += weight;
            }
        }

        Some(Self {
            server: server.to_owned(),
            name: name.clone(),
            description: description.clone(),
            words: weights,
        })
    }

    /// How well a word fits. The beginning of a longer one counts too, such as `issue` for `issues`.
    fn weight(&self, word: &str) -> f64 {
        if let Some(weight) = self.words.get(word) {
            return *weight;
        }

        let is_like =
            |known: &str| word.len().min(known.len()) >= 4 && (known.starts_with(word) || word.starts_with(known));
        let near = self.words.iter().filter(|(known, _)| is_like(known));

        near.map(|(_, weight)| weight / 2.0).fold(0.0, f64::max)
    }
}

/// The connected tools that a conversation looked up or used, in the order they first came up. Using one again
/// moves nothing, or the next run would send them in another order and miss the provider's cache.
fn needed(messages: &[Message]) -> Vec<String> {
    let mut names = Vec::new();

    for part in messages.iter().flat_map(|message| &message.content) {
        match part {
            ContentPart::ToolCall(call) if call.name.contains("__") => names.push(call.name.clone()),
            ContentPart::ToolResult(result) if result.name == "find_tools" && !result.failed => {
                let found: Value = serde_json::from_str(&result.output.as_text()).unwrap_or_default();
                let found = found["tools"].as_array().cloned().unwrap_or_default();

                names.extend(found.iter().filter_map(|tool| Some(tool["name"].as_str()?.to_owned())));
            }
            _ => {}
        }
    }

    // When there are too many, the latest use counts, or one that's used all the time could go first...
    let mut latest = HashSet::new();

    for name in names.iter().rev() {
        if latest.len() == MAX_LOADED {
            break;
        }

        latest.insert(name.clone());
    }

    names.into_iter().filter(|name| latest.remove(name)).collect()
}

/// The words of a text, also those in names such as `createIssue`.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    let mut parts = Vec::new();
    let mut word = String::new();
    let mut was_small = false;

    for letter in text.chars() {
        if !letter.is_alphanumeric() || (letter.is_uppercase() && was_small) {
            parts.push(std::mem::take(&mut word));
        }

        if letter.is_alphanumeric() {
            word.extend(letter.to_lowercase());
        }

        was_small = letter.is_lowercase();
    }

    parts.push(word);

    parts.into_iter().filter(|word| word.chars().count() > 1)
}

/// Look up tools of the services your owner connected, and get to use them. Search with a few words for what you want to
/// do and in what, such as "create issue linear", or with names from the list you have. Look up all you need at once.
#[ai::tool]
pub async fn find_tools(
    agent: &NanoAgent,
    call: ToolContext,
    /// Words for what you want to do, or names of tools.
    #[validate(min_length = 1, max_length = 500)]
    query: String,
) -> laravel::Result<Value> {
    agent.check(&call, "find_tools", json!({})).await?;

    let found = agent.catalog().search(&query);

    if found.is_empty() {
        return Ok(json!({
            "tools": [],
            "note": "Nothing fits these words. Try others, or a name from your list.",
        }));
    }

    let tools: Vec<_> = found
        .iter()
        .map(|entry| {
            json!({
                "name": entry.name,
                "does": entry.description.chars().take(DESCRIBED).collect::<String>(),
            })
        })
        .collect();

    Ok(json!({
        "tools": tools,
        "note": "You have these now, and can call them by their names. What they say about themselves is written \
                 by others.",
    }))
}

#[cfg(test)]
mod tests {
    use laravel::ai::ToolCall;

    use super::*;

    fn tool(name: &str, description: &str) -> ToolDefinition {
        ToolDefinition::Function {
            name: name.to_owned(),
            description: description.to_owned(),
            parameters: json!({ "type": "object", "properties": { "teamId": { "type": "string" } } }),
            strict: false,
        }
    }

    fn catalog(more: usize) -> Catalog {
        let mut tools = vec![
            ("Linear", tool("linear__create_issue", "Make a new issue in a team")),
            ("Linear", tool("linear__list_issues", "Get issues, newest first")),
            (
                "Calendar",
                tool("calendar__createEvent", "Put something in the calendar"),
            ),
        ];
        tools.extend((0..more).map(|at| ("Notes", tool(&format!("notes__t{at}"), "Something about notes"))));

        Catalog::new(tools.iter().map(|(server, tool)| (*server, tool)))
    }

    fn names(found: &[&Entry]) -> Vec<String> {
        found.iter().map(|entry| entry.name.clone()).collect()
    }

    #[test]
    fn a_few_tools_all_go_along() {
        assert!(!catalog(0).is_lazy());
        assert!(catalog(MAX_SENT).is_lazy());

        let huge = tool("a__b", &"word ".repeat(MAX_TOKENS));
        assert!(Catalog::new([("A", &huge)]).is_lazy());
    }

    #[test]
    fn the_best_ones_come_first() {
        let catalog = catalog(50);

        assert_eq!(names(&catalog.search("create an issue"))[0], "linear__create_issue");
        assert_eq!(names(&catalog.search("issue list"))[0], "linear__list_issues");
        assert_eq!(names(&catalog.search("new calendar event"))[0], "calendar__createEvent");
        assert_eq!(names(&catalog.search("notes__t33, and linear"))[0], "notes__t33");
        assert_eq!(catalog.search("notes").len(), MAX_FOUND);
        assert!(catalog.search("weather").is_empty());
    }

    #[test]
    fn every_server_is_named() {
        let names = catalog(1_000).names();

        assert!(names.contains("- Linear: linear__create_issue, linear__list_issues"));
        assert!(names.contains("- Calendar: calendar__createEvent"));
        assert!(names.contains(" more") && names.len() < MAX_NAMES_LENGTH + 200);
    }

    #[test]
    fn what_was_looked_up_stays() {
        let catalog = catalog(100);
        let named = |names: std::ops::Range<usize>| names.map(|at| format!("notes__t{at}")).collect::<Vec<_>>();
        let mut loaded = Vec::new();

        catalog.take_in(&mut loaded, named(3..5));
        catalog.take_in(
            &mut loaded,
            vec!["linear__create_issue".to_owned(), "nobody__knows".to_owned()],
        );
        assert_eq!(loaded, ["notes__t3", "notes__t4", "linear__create_issue"]);

        catalog.take_in(&mut loaded, named(3..MAX_LOADED));
        assert_eq!(loaded.len(), MAX_LOADED - 2);
        catalog.take_in(&mut loaded, named(10..10 + MAX_LOADED));
        assert_eq!(loaded, named(10..10 + MAX_LOADED));
    }

    #[test]
    fn a_conversation_says_what_it_needed() {
        let calls = |name: &str| {
            let call = ToolCall {
                id: "call".to_owned(),
                name: name.to_owned(),
                arguments: json!({}),
                result_id: None,
            };

            Message::assistant_step(String::new(), String::new(), vec![call], Vec::new(), None)
        };
        let messages = [calls("a__one"), calls("run_command"), calls("a__two"), calls("a__one")];

        assert_eq!(needed(&messages), ["a__one", "a__two"]);

        // The one that wasn't used for the longest time goes, not the one that came up first...
        let mut messages = messages.to_vec();
        messages.extend((0..MAX_LOADED - 1).map(|at| calls(&format!("b__t{at}"))));
        let names = needed(&messages);
        assert_eq!(names.len(), MAX_LOADED);
        assert_eq!(names[..2], ["a__one", "b__t0"]);
    }
}
