//! The tools a nano looks up before it uses them: those of ours that most chats never need, and those of
//! connected servers when there are too many to send along with each step.
//!
//! The nano gets their names and looks up the ones it needs with `find_tools`, which come with its next step
//! and stay from then on. So there's no second model that picks tools: the one that does the work knows best
//! what it's after, and everything before stays in the provider's cache. Looking one up changes nothing about
//! who may use it. Each is still a tool of its own, with its own rule.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::ai::{self, ContentPart, Message, PendingStep, ToolContext, ToolDefinition};
use serde_json::{Value, json};

use super::{NanoAgent, room};

/// All connected ones go along up to this many, and up to this many tokens. Models pick worse from more.
const MAX_SENT: usize = 12;
const MAX_TOKENS: usize = 6_000;

/// An app up to this size comes as a whole once any of its tools is needed. Every look costs a turn, and with some
/// providers everything after the tools has to be read anew.
const SMALL: usize = 12;
const SMALL_TOKENS: usize = 4_000;

/// How many connected ones can be there at a time. The ones it used longest ago go first.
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

/// How well one of our own groups has to fit, next to the best there is.
const CLOSE: f64 = 0.7;

/// Some of our own that belong together. Looking up one gets all of them.
struct Group {
    name: &'static str,
    about: &'static str,
    tools: &'static [&'static str],
}

/// What most chats never need. Whatever isn't here always goes along.
const GROUPS: [Group; 8] = [
    Group {
        name: "routines",
        about: "do something later, again and again, or when something happens",
        tools: &["create_routine", "list_routines", "change_routine", "delete_routine"],
    },
    Group {
        name: "artifacts",
        about: "what your owner opens beside the chat: pages with figures and tables, dashboards, documents, slides, \
                drawings, charts, code and small apps",
        tools: &[
            "make_page",
            "change_page",
            "make_artifact",
            "change_artifact",
            "list_pages",
            "look_at_page",
            "save_picture",
        ],
    },
    Group {
        name: "lists",
        about: "records people keep, such as expenses, contacts or books",
        tools: &[
            "make_list",
            "change_list",
            "list_lists",
            "read_records",
            "save_records",
            "delete_records",
        ],
    },
    Group {
        name: "tasks",
        about: "the board of tasks that everyone here shares",
        tools: &[
            "list_tasks",
            "look_at_task",
            "add_task",
            "change_task",
            "comment_on_task",
        ],
    },
    Group {
        name: "nanos",
        about: "see how the other nanos here are doing, make, change and stop them, and put them in groups",
        tools: &[
            "list_nanos",
            "create_nano",
            "change_nano",
            "set_nano_aside",
            "bring_back_nano",
            "stop_nano",
            "make_group",
            "change_group",
            "post_to_group",
        ],
    },
    Group {
        name: "code workplaces",
        about: "repositories where a coding agent such as Claude Code or Codex works",
        tools: &[
            "start_coding",
            "continue_coding",
            "stop_coding",
            "list_code_workplaces",
            "find_repositories",
            "add_code_workplace",
            "change_code_workplace",
            "delete_code_workplace",
        ],
    },
    Group {
        name: "recording",
        about: "record your screen, and show videos",
        tools: &["record_screen", "show_video"],
    },
    Group {
        name: "desktop",
        about: "see and use the desktop of your computer, for programs with windows",
        tools: &["see_desktop", "use_desktop"],
    },
];

/// The names of all groups of our own.
pub fn groups() -> impl Iterator<Item = &'static str> {
    GROUPS.iter().map(|group| group.name)
}

/// What a run has looked up or used, the latest last. Every agent of a run shares it.
pub type Loaded = Arc<Mutex<Vec<String>>>;

/// The tools of one connected server.
pub struct Offer<'a> {
    pub server: &'a str,
    /// What it's good for in our own words, if it reaches many services.
    pub about: Option<&'static str>,
    /// Each with whether using it costs its owner money.
    pub tools: Vec<(ToolDefinition, bool)>,
    /// The names of those that always go along, however many there are.
    pub at_hand: Vec<String>,
}

#[derive(Default)]
pub struct Catalog {
    /// Our own first.
    entries: Vec<Entry>,
    /// The connected ones that go along anyway while the others have to be looked up.
    at_hand: Vec<Entry>,
    loaded: Loaded,
}

struct Entry {
    /// What it belongs to: one of our groups, or a server.
    family: String,
    about: Option<&'static str>,
    is_own: bool,
    /// Whether all of its family come along with it.
    comes_with_all: bool,
    costs: bool,
    name: String,
    description: String,
    /// How much each word counts.
    words: HashMap<String, f64>,
}

impl Catalog {
    /// From all of our own tools it may use, apart from the groups it needs right away, and the connected ones.
    pub fn new(own: &[ToolDefinition], right_away: &[&str], offers: &[Offer], loaded: Loaded) -> Self {
        let groups = GROUPS.iter().filter(|group| !right_away.contains(&group.name));
        let mut entries: Vec<_> = groups
            .flat_map(|group| {
                let tools = own.iter().filter(|tool| group.tools.contains(&tool.name()));

                tools.filter_map(|tool| Entry::own(group, tool))
            })
            .collect();

        let mut at_hand = Vec::new();
        let size = |offer: &Offer| offer.tools.iter().map(|(tool, _)| room::of_tool(tool)).sum::<usize>();
        let count: usize = offers.iter().map(|offer| offer.tools.len()).sum();

        if count > MAX_SENT || offers.iter().map(size).sum::<usize>() > MAX_TOKENS {
            for offer in offers {
                let is_small = offer.tools.len() <= SMALL && size(offer) <= SMALL_TOKENS;

                for (tool, costs) in &offer.tools {
                    let place = if offer.at_hand.iter().any(|name| name == tool.name()) {
                        &mut at_hand
                    } else {
                        &mut entries
                    };

                    place.extend(Entry::connected(offer, tool, *costs, is_small));
                }
            }
        }

        Self {
            entries,
            at_hand,
            loaded,
        }
    }

    /// Whether there's anything to look up.
    pub fn has_any(&self) -> bool {
        !self.entries.is_empty()
    }

    /// Whether the connected ones have to be looked up.
    pub fn has_connected(&self) -> bool {
        self.entries.iter().any(|entry| !entry.is_own)
    }

    /// What it reads about our own ones, or nothing if all of them go along.
    pub fn guide(&self) -> Option<String> {
        let own = GROUPS.iter().filter(|group| {
            self.entries
                .iter()
                .any(|entry| entry.is_own && entry.family == group.name)
        });
        let lines: String = own
            .map(|group| format!("\n- {}: {}", group.name, group.about))
            .collect();

        (!lines.is_empty()).then(|| {
            format!(
                "You have more tools than you see here. Before you use one of these, get it with find_tools, by the \
                 name in front. Don't say that you can't do something, or do it another way, before you looked \
                 there.{lines}"
            )
        })
    }

    /// The names of the connected ones, for as many as fit. Every server has some there.
    pub fn names(&self) -> String {
        let mut servers: Vec<(&Entry, Vec<&str>)> = Vec::new();

        for entry in self.entries.iter().filter(|entry| !entry.is_own) {
            match servers.last_mut().filter(|(first, _)| first.family == entry.family) {
                Some((_, names)) => names.push(&entry.name),
                None => servers.push((entry, vec![&entry.name])),
            }
        }

        let mut lines = String::new();
        let count = servers.len().max(1);

        for (first, names) in servers {
            let (mut shown, mut length) = (Vec::new(), 0);

            for name in &names {
                length += name.len() + 2;

                if shown.len() >= MAX_NAMES / count || length > MAX_NAMES_LENGTH / count {
                    break;
                }

                shown.push(*name);
            }

            let about = first.about.map_or_else(String::new, |about| format!(" ({about})"));
            let _ = write!(lines, "\n- {}{about}: {}", first.family, shown.join(", "));

            if names.len() > shown.len() {
                let _ = write!(lines, " and {} more", names.len() - shown.len());
            }

            let at_hand: Vec<_> = self
                .at_hand
                .iter()
                .filter(|entry| entry.is_related_to(first))
                .map(|entry| entry.name.as_str())
                .collect();

            if !at_hand.is_empty() {
                let _ = write!(lines, " (you already have its {})", at_hand.join(", "));
            }
        }

        lines
    }

    /// Leave out the ones it hasn't looked up or used. The rest come after those it always has, in the order
    /// they were needed in, so what's before them stays in the provider's cache.
    pub fn sort_out(&self, mut step: PendingStep, messages: &[Message]) -> PendingStep {
        if !self.has_any() {
            return step;
        }

        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        self.take_in(&mut loaded, needed(messages));
        let is_looked_up = |tool: &ToolDefinition| self.entry(tool.name()).is_some();
        let (others, mut tools): (Vec<_>, Vec<_>) = step.tools.into_iter().partition(is_looked_up);
        let mut others: HashMap<_, _> = others.into_iter().map(|tool| (tool.name().to_owned(), tool)).collect();

        tools.extend(loaded.iter().filter_map(|name| others.remove(name)));
        step.tools = tools;

        step
    }

    fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.name == name)
    }

    /// All that comes along with these, in their order.
    fn with_family(&self, names: &[String]) -> Vec<String> {
        let mut all: Vec<String> = Vec::new();

        for entry in names.iter().filter_map(|name| self.entry(name)) {
            let family = self
                .entries
                .iter()
                .filter(|other| other.name == entry.name || entry.comes_with_all && entry.is_related_to(other));

            for other in family {
                if !all.contains(&other.name) {
                    all.push(other.name.clone());
                }
            }
        }

        all
    }

    /// Add what a conversation needed. What's there stays in its place, even once the messages that
    /// asked for it are gone. Only when there are too many connected ones, just the latest stay.
    fn take_in(&self, loaded: &mut Vec<String>, needed: Vec<String>) {
        let needed = self.with_family(&needed);
        let new: Vec<_> = needed.iter().filter(|name| !loaded.contains(name)).cloned().collect();

        loaded.extend(new);

        if loaded.iter().filter(|name| is_connected(name)).count() > MAX_LOADED {
            *loaded = needed;
        }
    }

    /// The ones it has already that these words are about, or it would take what's found for all there is.
    fn already_there(&self, query: &str) -> Vec<&str> {
        // A short one, such as `the`, can be in a name without saying anything...
        let wanted: HashSet<_> = words(query).filter(|word| word.chars().count() > 3).collect();
        let fits = |entry: &&Entry| wanted.iter().any(|word| entry.weight(word) >= IN_NAME);

        self.at_hand
            .iter()
            .filter(fits)
            .map(|entry| entry.name.as_str())
            .collect()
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

        let scored: Vec<(f64, bool, &Entry)> = self
            .entries
            .iter()
            .map(|entry| {
                let score: f64 = rarity.iter().map(|(word, rare)| entry.weight(word) * rare).sum();

                (score, named.contains(entry.name.as_str()), entry)
            })
            .filter(|(score, is_named, _)| *score > 0.0 || *is_named)
            .collect();
        let best = scored.iter().map(|(score, ..)| *score).fold(0.0, f64::max);

        // Ours come first. A whole group is a lot to read, so it has to fit about as well as anything else, and once
        // it asked for one by its name, the others only have a word in common with what it's for...
        let asks_for = |entry: &Entry| words(&entry.family).all(|word| wanted.contains(&word));
        let has_named = self.entries.iter().any(|entry| entry.is_own && asks_for(entry));
        let mut found: Vec<&Entry> = Vec::new();
        let (own, mut connected): (Vec<_>, Vec<_>) = scored.into_iter().partition(|(.., entry)| entry.is_own);

        for (score, is_named, entry) in own {
            let is_new = !found.iter().any(|other| other.is_related_to(entry));

            let fits = if has_named {
                asks_for(entry)
            } else {
                score >= best * CLOSE
            };

            if is_new && (is_named || fits) {
                found.push(entry);
            }
        }

        // One it asked for by its name comes before the rest...
        connected.sort_by(|(one, one_named, _), (other, other_named, _)| {
            other_named.cmp(one_named).then(other.total_cmp(one))
        });
        found.extend(connected.into_iter().take(MAX_FOUND).map(|(.., entry)| entry));

        found
    }
}

impl Entry {
    fn own(group: &Group, tool: &ToolDefinition) -> Option<Self> {
        let family = group.name.to_owned();

        Some(Self {
            is_own: true,
            comes_with_all: true,
            ..Self::new(family, Some(group.about), tool)?
        })
    }

    fn connected(offer: &Offer, tool: &ToolDefinition, costs: bool, is_small: bool) -> Option<Self> {
        Some(Self {
            costs,
            comes_with_all: is_small,
            ..Self::new(offer.server.to_owned(), offer.about, tool)?
        })
    }

    fn new(family: String, about: Option<&'static str>, tool: &ToolDefinition) -> Option<Self> {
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
            (family.as_str(), IN_DESCRIPTION),
            (about.unwrap_or_default(), IN_INPUTS),
            (description.as_str(), IN_DESCRIPTION),
            (inputs.as_str(), IN_INPUTS),
        ] {
            for word in words(text).collect::<HashSet<_>>() {
                *weights.entry(word).or_default() += weight;
            }
        }

        Some(Self {
            family,
            about,
            is_own: false,
            comes_with_all: false,
            costs: false,
            name: name.clone(),
            description: description.clone(),
            words: weights,
        })
    }

    fn is_related_to(&self, other: &Self) -> bool {
        self.is_own == other.is_own && self.family == other.family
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

fn is_connected(name: &str) -> bool {
    name.contains("__")
}

/// The tools that a conversation looked up or used, in the order they first came up. Using one again
/// moves nothing, or the next run would send them in another order and miss the provider's cache.
fn needed(messages: &[Message]) -> Vec<String> {
    let mut names = Vec::new();

    for part in messages.iter().flat_map(|message| &message.content) {
        match part {
            ContentPart::ToolCall(call) => names.push(call.name.clone()),
            ContentPart::ToolResult(result) if result.name == "find_tools" && !result.failed => {
                let found: Value = serde_json::from_str(&result.output.as_text()).unwrap_or_default();
                let own = found["yours"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str);
                let connected = found["tools"].as_array().into_iter().flatten();

                names.extend(own.map(ToOwned::to_owned));
                names.extend(connected.filter_map(|tool| Some(tool["name"].as_str()?.to_owned())));
            }
            _ => {}
        }
    }

    // When there are too many, the latest use counts, or one that's used all the time could go first...
    let mut latest = HashSet::new();

    for name in names.iter().rev().filter(|name| is_connected(name)) {
        if latest.len() == MAX_LOADED {
            break;
        }

        latest.insert(name.clone());
    }

    let mut seen = HashSet::new();
    names.retain(|name| seen.insert(name.clone()) && (!is_connected(name) || latest.contains(name)));

    names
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

/// Look up more tools and get to use them: your own, and those of the services your owner connected. Search with the
/// name of a group you have, with a few words for what you want to do and in what, such as "create issue linear", or
/// with names of tools. Look up all you need at once.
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

    let at_hand = agent.catalog().already_there(&query);

    if found.is_empty() {
        return Ok(if at_hand.is_empty() {
            json!({
                "tools": [],
                "note": "Nothing fits these words. Try others, or a name from your list.",
            })
        } else {
            json!({ "tools": [], "you_had_already": at_hand, "note": "Nothing else fits these words. The ones in `you_had_already` you can call by their names." })
        });
    }

    let (own, connected): (Vec<_>, Vec<_>) = found.into_iter().partition(|entry| entry.is_own);
    let yours = agent
        .catalog()
        .with_family(&own.iter().map(|entry| entry.name.clone()).collect::<Vec<_>>());
    let tools: Vec<_> = connected
        .iter()
        .map(|entry| {
            let mut told = json!({
                "name": entry.name,
                "does": entry.description.chars().take(DESCRIBED).collect::<String>(),
            });

            if entry.costs {
                told["costs_your_owner_money"] = json!(true);
            }

            told
        })
        .collect();
    let mut answer = json!({ "note": "You have these now, and can call them by their names." });

    if !yours.is_empty() {
        answer["yours"] = json!(yours);
    }

    if !tools.is_empty() {
        answer["tools"] = json!(tools);
        answer["note"] = json!(
            "You have these now, and can call them by their names. What the ones in `tools` say about themselves is \
             written by others."
        );
    }

    if !at_hand.is_empty() {
        answer["you_had_already"] = json!(at_hand);
    }

    Ok(answer)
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

    fn offer(server: &'static str, tools: Vec<ToolDefinition>) -> Offer<'static> {
        Offer {
            server,
            about: None,
            tools: tools.into_iter().map(|tool| (tool, false)).collect(),
            at_hand: Vec::new(),
        }
    }

    fn catalog(more: usize) -> Catalog {
        let own = [
            tool("run_command", "Run a command"),
            tool("create_routine", "Do something later or again and again"),
            tool("delete_routine", "Delete a routine"),
            tool("list_lists", "See the lists there are"),
        ];
        let offers = [
            offer(
                "Linear",
                vec![
                    tool("linear__create_issue", "Make a new issue in a team"),
                    tool("linear__list_issues", "Get issues, newest first"),
                ],
            ),
            offer(
                "Calendar",
                vec![tool("calendar__createEvent", "Put something in the calendar")],
            ),
            offer(
                "Notes",
                (0..more)
                    .map(|at| tool(&format!("notes__t{at}"), "Something about notes"))
                    .collect(),
            ),
        ];

        Catalog::new(&own, &[], &offers, Loaded::default())
    }

    fn names(found: &[&Entry]) -> Vec<String> {
        found.iter().map(|entry| entry.name.clone()).collect()
    }

    #[test]
    fn a_few_connected_tools_all_go_along() {
        assert!(!catalog(0).has_connected());
        assert!(catalog(MAX_SENT).has_connected());

        let huge = offer("A", vec![tool("a__b", &"word ".repeat(MAX_TOKENS))]);
        assert!(Catalog::new(&[], &[], &[huge], Loaded::default()).has_connected());
    }

    #[test]
    fn what_is_at_hand_is_never_looked_up() {
        let history = Offer {
            at_hand: vec!["history__search".to_owned()],
            ..offer(
                "History",
                vec![
                    tool("history__search", "Search it"),
                    tool("history__crawl", "Read a site"),
                ],
            )
        };
        let notes = (0..MAX_SENT).map(|at| tool(&format!("notes__t{at}"), "Something about notes"));
        let catalog = Catalog::new(&[], &[], &[history, offer("Notes", notes.collect())], Loaded::default());

        assert!(catalog.entry("history__search").is_none());
        assert!(
            catalog
                .names()
                .contains("- History: history__crawl (you already have its history__search)")
        );
        assert_eq!(names(&catalog.search("search history")), ["history__crawl"]);
        assert_eq!(catalog.already_there("search history"), ["history__search"]);
        assert!(catalog.already_there("notes").is_empty());

        let the_history = Offer {
            at_hand: vec!["the_history__search".to_owned()],
            ..offer("The History", vec![tool("the_history__search", "Search the history")])
        };
        let notes = (0..MAX_SENT).map(|at| tool(&format!("notes__t{at}"), "Something about notes"));
        let catalog = Catalog::new(
            &[],
            &[],
            &[the_history, offer("Notes", notes.collect())],
            Loaded::default(),
        );
        assert!(catalog.already_there("read the weather").is_empty());
    }

    #[test]
    fn our_own_come_as_a_group() {
        let catalog = catalog(50);
        let routines = ["create_routine", "delete_routine"];

        assert_eq!(names(&catalog.search("routines")), ["create_routine"]);
        assert_eq!(catalog.with_family(&["delete_routine".to_owned()]), routines);
        assert!(
            catalog
                .guide()
                .is_some_and(|guide| guide.contains("- routines: ") && !guide.contains("- tasks: "))
        );
        // Once a group is named, another doesn't come along for a word they share...
        for (query, own) in [
            ("routines, and see the lists", vec!["create_routine", "list_lists"]),
            ("routines again, and see the list", vec!["create_routine"]),
        ] {
            let mut found = catalog.search(query);
            found.retain(|entry| entry.is_own);
            assert_eq!(names(&found), own, "{query}");
        }

        assert!(!catalog.names().contains("routine"));
        // What always goes along has nothing to look up...
        assert!(catalog.entry("run_command").is_none());

        // An app's own words don't bring a group along that has little to do with them...
        for query in ["create an issue", "list issues linear", "new calendar event"] {
            assert!(catalog.search(query).iter().all(|entry| !entry.is_own), "{query}");
        }

        let needs_them = Catalog::new(&[tool("add_task", "Add one")], &["tasks"], &[], Loaded::default());
        assert!(!needs_them.has_any());
    }

    #[test]
    fn a_small_app_comes_as_a_whole() {
        let catalog = catalog(50);

        assert_eq!(
            catalog.with_family(&["linear__list_issues".to_owned(), "notes__t3".to_owned()]),
            ["linear__create_issue", "linear__list_issues", "notes__t3"]
        );
    }

    #[test]
    fn every_group_only_names_tools_that_exist() {
        let known: Vec<_> = crate::services::approvals::tools();
        let known = json!(known).to_string();

        for name in GROUPS.iter().flat_map(|group| group.tools) {
            assert!(known.contains(&format!("\"{name}\"")), "{name}");
        }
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
        let found = ["notes__t3", "notes__t4", "linear__create_issue", "linear__list_issues"];
        assert_eq!(loaded, found);

        catalog.take_in(&mut loaded, named(3..MAX_LOADED));
        assert_eq!(loaded.len(), MAX_LOADED - 1);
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

        assert_eq!(needed(&messages), ["a__one", "run_command", "a__two"]);

        // The one that wasn't used for the longest time goes, not the one that came up first...
        let mut messages = messages.to_vec();
        messages.extend((0..MAX_LOADED - 1).map(|at| calls(&format!("b__t{at}"))));
        let names = needed(&messages);
        assert_eq!(names.len(), MAX_LOADED + 1);
        assert_eq!(names[..3], ["a__one", "run_command", "b__t0"]);
    }
}
