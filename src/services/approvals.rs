use laravel::http::client::reqwest::Url;
use serde::Serialize;
use serde_json::Value;

use crate::models::{ApprovalMode, Effect, RuleKind};

/// What a tool can do, as far as asking its owner goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declared {
    pub reach: Reach,
    /// Whether what it returns may hold words that neither the owner nor this nano wrote.
    pub brings_outside: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// It only looks, or does something that can't matter later.
    Looks,
    /// It changes something, or sends something out.
    Acts,
    /// It reaches the web address in this argument.
    Visits(&'static str),
    /// What it saves is still there in later chats.
    Lasts(Lasting),
    /// Nobody said, so its owner decides every time.
    Unknown,
}

/// Something later runs read as if it can be trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lasting {
    Memory,
    Routine,
    Instructions,
}

/// Every tool a nano may have, for the list someone picks a rule from.
const TOOLS: [&str; 14] = [
    "run_command",
    "write_file",
    "edit_file",
    "open_page",
    "click",
    "type_text",
    "list_files",
    "read_file",
    "read_page",
    "take_screenshot",
    "remember",
    "correct_memory",
    "forget_memory",
    "recall_memory",
];

#[derive(Serialize)]
pub struct ListedTool {
    name: &'static str,
    /// Whether it ever asks, so allowing it makes a difference. Any tool can be blocked.
    can_allow: bool,
}

pub fn tools() -> Vec<ListedTool> {
    let listed = TOOLS.iter().map(|&name| ListedTool {
        name,
        can_allow: matches!(Declared::of(name).reach, Reach::Acts | Reach::Visits(_)),
    });

    listed.collect()
}

impl Declared {
    const LOOKS: Self = Self::new(Reach::Looks, false);
    const READS: Self = Self::new(Reach::Looks, true);

    /// A tool on someone else's server: it may do anything, and return anything.
    pub const EXTERNAL: Self = Self::new(Reach::Acts, true);

    const fn new(reach: Reach, brings_outside: bool) -> Self {
        Self { reach, brings_outside }
    }

    /// Every tool a nano has is declared here, by its name. One that's missing always asks, in every
    /// mode, and what it returns counts as outside content.
    pub fn of(tool: &str) -> Self {
        match tool {
            "recall_memory" | "take_screenshot" => Self::LOOKS,
            "list_files" | "read_file" | "read_page" => Self::READS,
            "run_command" => Self::new(Reach::Acts, true),
            "write_file" | "edit_file" => Self::new(Reach::Acts, false),
            "open_page" => Self::new(Reach::Visits("address"), true),
            "click" | "type_text" => Self::new(Reach::Visits("site"), true),
            "remember" | "correct_memory" | "forget_memory" => Self::new(Reach::Lasts(Lasting::Memory), false),
            _ => Self::new(Reach::Unknown, true),
        }
    }

    /// The rule that "Always allow" saves for a call. Some calls can't have one.
    pub fn lasting_yes(self, tool: &str, arguments: &Value) -> Option<(RuleKind, String)> {
        match self.reach {
            Reach::Acts => Some((RuleKind::Tool, tool.to_owned())),
            Reach::Visits(argument) => {
                Site::of(arguments[argument].as_str()?).map(|site| (RuleKind::Site, site.to_string()))
            }
            Reach::Looks | Reach::Lasts(_) | Reach::Unknown => None,
        }
    }
}

/// Where a web address leads. Always the host itself, never text that only looks like it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    host: String,
    /// Only when the address names one that isn't usual.
    port: Option<u16>,
}

impl std::fmt::Display for Site {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.port {
            Some(port) => write!(f, "{}:{port}", self.host),
            None => f.write_str(&self.host),
        }
    }
}

impl Site {
    /// Read a full address the way the browser does.
    pub fn of(address: &str) -> Option<Self> {
        let url = Url::parse(address).ok()?;

        if !["http", "https"].contains(&url.scheme()) {
            return None;
        }

        // Both spellings of a name lead to the same place...
        let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
        let is_plain = |c: char| c.is_ascii_alphanumeric() || "-._:[]".contains(c);

        (!host.is_empty() && host.chars().all(is_plain)).then(|| Self { host, port: url.port() })
    }

    /// Read what someone typed for a rule, with or without the `https://`.
    pub fn typed(text: &str) -> Option<Self> {
        let text = text.trim();

        if text.contains("://") {
            Self::of(text)
        } else {
            Self::of(&format!("https://{text}"))
        }
    }

    /// Whether this is the host itself or a name under it. The port makes no difference.
    fn is_within(&self, other: &Self) -> bool {
        self.host == other.host
            || self
                .host
                .strip_suffix(&other.host)
                .is_some_and(|rest| rest.ends_with('.'))
    }
}

/// Something that's always allowed, or never.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub kind: RuleKind,
    pub value: String,
    pub effect: Effect,
}

/// What applies to a nano's actions right now.
#[derive(Clone, Debug)]
pub struct Standing {
    pub mode: ApprovalMode,
    pub rules: Vec<Rule>,
    /// Whether anything the model is given may have been written by a stranger.
    pub outside: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// The owner decides.
    Ask,
    /// The checking model decides, and the owner does if it can't.
    Review,
    /// Blocked. Nobody is asked.
    Refuse(String),
}

impl Standing {
    /// The one place that says whether a nano may do something. A block goes first, in every mode.
    pub fn decide(&self, tool: &str, arguments: &Value) -> Verdict {
        let declared = Declared::of(tool);
        let site = match declared.reach {
            Reach::Visits(argument) => Some(arguments[argument].as_str().and_then(Site::of)),
            _ => None,
        };

        if self.has(RuleKind::Tool, tool, Effect::Block) {
            return Verdict::Refuse(
                "Your owner blocked this tool. Don't try to get the same result another way.".into(),
            );
        }

        match &site {
            Some(Some(site)) if self.blocks(site) => return Verdict::Refuse(blocked(site)),
            // It could lead to a blocked site...
            Some(None) if self.blocked_sites().next().is_some() => {
                return Verdict::Refuse("That isn't a full web address.".into());
            }
            _ => {}
        }

        match (declared.reach, self.mode) {
            (Reach::Unknown, _) => Verdict::Ask,
            (Reach::Looks, _) | (_, ApprovalMode::Never) => Verdict::Allow,
            // These are what planted text aims for, so no rule skips the check...
            (Reach::Lasts(kind), mode) => match (kind, self.outside, mode) {
                (Lasting::Instructions, false, _) | (_, true, ApprovalMode::Ask) => Verdict::Ask,
                (_, true, _) => Verdict::Review,
                (Lasting::Memory | Lasting::Routine, false, _) => Verdict::Allow,
            },
            (Reach::Acts, _) if self.has(RuleKind::Tool, tool, Effect::Allow) => Verdict::Allow,
            (Reach::Visits(_), _) if self.has(RuleKind::Tool, tool, Effect::Allow) => Verdict::Allow,
            (Reach::Visits(_), _) if site.flatten().is_some_and(|site| self.allows(&site)) => Verdict::Allow,
            (Reach::Acts | Reach::Visits(_), ApprovalMode::Auto) => Verdict::Review,
            (Reach::Acts | Reach::Visits(_), ApprovalMode::Ask) => Verdict::Ask,
        }
    }

    /// Why a nano may not read the page at an address, if its owner blocked the site. A page can lead
    /// there by itself.
    pub fn refuses_page(&self, address: &str) -> Option<String> {
        match Site::of(address) {
            Some(site) => self.blocks(&site).then(|| blocked(&site)),
            None => None,
        }
    }

    fn has(&self, kind: RuleKind, value: &str, effect: Effect) -> bool {
        self.rules
            .iter()
            .any(|rule| rule.kind == kind && rule.value == value && rule.effect == effect)
    }

    /// Exactly this site. A name under it can belong to someone else.
    fn allows(&self, site: &Site) -> bool {
        self.has(RuleKind::Site, &site.to_string(), Effect::Allow)
    }

    /// This site, or one it's under.
    fn blocks(&self, site: &Site) -> bool {
        self.blocked_sites().any(|blocked| site.is_within(&blocked))
    }

    fn blocked_sites(&self) -> impl Iterator<Item = Site> {
        self.rules
            .iter()
            .filter(|rule| rule.kind == RuleKind::Site && rule.effect == Effect::Block)
            .filter_map(|rule| Site::typed(&rule.value))
    }
}

fn blocked(site: &Site) -> String {
    format!("Your owner blocked {site}. Don't try to reach it another way.")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn rule(kind: RuleKind, value: &str, effect: Effect) -> Rule {
        Rule {
            kind,
            value: value.to_owned(),
            effect,
        }
    }

    fn standing(mode: ApprovalMode, outside: bool, rules: Vec<Rule>) -> Standing {
        Standing { mode, rules, outside }
    }

    const MODES: [ApprovalMode; 3] = [ApprovalMode::Ask, ApprovalMode::Auto, ApprovalMode::Never];

    fn open(address: &str) -> Value {
        json!({ "address": address })
    }

    #[test]
    fn a_tool_nobody_declared_always_asks() {
        let allowed = vec![rule(RuleKind::Tool, "launch", Effect::Allow)];

        for mode in MODES {
            assert_eq!(
                standing(mode, false, allowed.clone()).decide("launch", &json!({})),
                Verdict::Ask
            );
        }

        assert!(Declared::of("launch").brings_outside);
    }

    #[test]
    fn a_block_wins_in_every_mode() {
        for mode in MODES {
            let tool = standing(mode, false, vec![rule(RuleKind::Tool, "read_file", Effect::Block)]);
            assert!(matches!(tool.decide("read_file", &json!({})), Verdict::Refuse(_)));

            let site = standing(
                mode,
                false,
                vec![
                    rule(RuleKind::Tool, "open_page", Effect::Allow),
                    rule(RuleKind::Site, "example.com", Effect::Block),
                ],
            );

            for address in [
                "https://example.com/a",
                "http://EXAMPLE.com.:8443",
                "https://deep.example.com",
                "https:\\\\example.com",
                "https://user@example.com",
                "https://ex\u{ff41}mple.com",
                "not an address",
            ] {
                assert!(
                    matches!(site.decide("open_page", &open(address)), Verdict::Refuse(_)),
                    "{address}"
                );
            }

            assert!(!matches!(
                site.decide("open_page", &open("https://notexample.com")),
                Verdict::Refuse(_)
            ));
        }
    }

    #[test]
    fn an_allowed_site_is_only_that_site() {
        let standing = standing(
            ApprovalMode::Ask,
            true,
            vec![rule(RuleKind::Site, "example.com", Effect::Allow)],
        );

        for address in ["https://example.com", "https://Example.com./path?q=1"] {
            assert_eq!(
                standing.decide("open_page", &open(address)),
                Verdict::Allow,
                "{address}"
            );
        }

        for address in [
            "https://example.com.evil.test",
            "https://evil.test/example.com",
            "https://example.com@evil.test",
            "https://evil.test#example.com",
            "https://www.example.com",
            "https://example.com:8443",
            "https://ex\u{430}mple.com",
            "javascript:example.com",
            "example.com",
            "",
        ] {
            assert_eq!(standing.decide("open_page", &open(address)), Verdict::Ask, "{address}");
        }

        // The page a click is on counts, and other tools don't...
        assert_eq!(
            standing.decide("click", &json!({ "site": "https://example.com" })),
            Verdict::Allow
        );
        assert_eq!(
            standing.decide(
                "click",
                &json!({ "site": "https://evil.test", "label": "https://example.com" })
            ),
            Verdict::Ask
        );
        assert_eq!(
            standing.decide("run_command", &json!({ "command": "curl https://example.com" })),
            Verdict::Ask
        );
    }

    #[test]
    fn saving_to_memory_is_free_until_outside_content_comes_in() {
        let allowed = vec![rule(RuleKind::Tool, "remember", Effect::Allow)];

        for tool in ["remember", "correct_memory", "forget_memory"] {
            for (mode, outside, verdict) in [
                (ApprovalMode::Ask, false, Verdict::Allow),
                (ApprovalMode::Auto, false, Verdict::Allow),
                (ApprovalMode::Ask, true, Verdict::Ask),
                (ApprovalMode::Auto, true, Verdict::Review),
                (ApprovalMode::Never, true, Verdict::Allow),
            ] {
                // An allow rule makes no difference...
                assert_eq!(
                    standing(mode, outside, allowed.clone()).decide(tool, &json!({})),
                    verdict
                );
            }
        }
    }

    #[test]
    fn each_mode_treats_an_action_its_own_way() {
        for (mode, verdict) in [
            (ApprovalMode::Ask, Verdict::Ask),
            (ApprovalMode::Auto, Verdict::Review),
            (ApprovalMode::Never, Verdict::Allow),
        ] {
            assert_eq!(
                standing(mode, false, Vec::new()).decide("run_command", &json!({})),
                verdict
            );
            assert_eq!(
                standing(mode, true, Vec::new()).decide("read_file", &json!({})),
                Verdict::Allow
            );

            let allowed = vec![rule(RuleKind::Tool, "run_command", Effect::Allow)];
            assert_eq!(
                standing(mode, true, allowed).decide("run_command", &json!({})),
                Verdict::Allow
            );
        }
    }

    #[test]
    fn a_rule_is_read_the_same_way_as_an_address() {
        for text in ["example.com", " https://Example.com/path ", "EXAMPLE.com."] {
            assert_eq!(
                Site::typed(text).map(|site| site.to_string()).as_deref(),
                Some("example.com")
            );
        }

        for text in ["", "*.example.com", "ftp://example.com", "a b.com"] {
            assert!(Site::typed(text).is_none(), "{text}");
        }

        assert_eq!(
            Site::typed("b\u{fc}cher.test").map(|site| site.host).as_deref(),
            Some("xn--bcher-kva.test")
        );
    }
}
