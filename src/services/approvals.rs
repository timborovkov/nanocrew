use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, Ipv6Addr};

use laravel::ai::{ToolOutput, ToolResult};
use laravel::http::client::reqwest::Url;
use serde::Serialize;
use serde_json::{Value, json};

use crate::actions::keychain::read_site;
use crate::actions::page_links;
use crate::models::{ApprovalMode, Effect, Review, RuleKind, ToolRule, YesToList};
use crate::services::api::Operation;
use crate::services::mcp::schemas::SEPARATOR;
use crate::services::search_words::carry_something;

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
    /// It changes a list or the board of tasks. Everyone sees what's in there, a deleted record comes back,
    /// and each record or task says itself whether a stranger may have shaped it, so nothing passes for the
    /// owner's words later. Many changes at once are another matter, see `CHANGED_FREELY`.
    Keeps,
    /// It writes to the nano's memory. An entry says itself whether a stranger may have shaped it, and marks
    /// every chat that sees it until its owner looked at it, so nobody has to be asked first. Forgetting
    /// one leaves nothing to mark, so that's `Lasts`.
    Remembers,
    /// It adds a note where its owner wants to read what their nanos worked on. They chose that place, and turned
    /// it on for this, so nobody has to be asked each time.
    Reports,
    /// It looks something up with the words in this argument, which leave for a search service.
    Searches(&'static str),
    /// What it saves is still there in later chats.
    Lasts(Lasting),
    /// It makes another nano, or changes one. What that one does from then on follows from it, so with
    /// anything from outside in sight its owner always has a say, in every mode.
    Manages,
    /// It hands the screen to the owner, so only they can say when it's done.
    HandsOver,
    /// It asks the owner for a login for the site in this argument, which only they can give.
    WantsLogin(&'static str),
    /// It types a login of its owner on the site in this argument. The login itself says whether they're asked.
    SignsIn(&'static str),
    /// It pays on the site in this argument, with a card of its owner. No rule and no mode lets that go without them.
    Pays(&'static str),
    /// It has a coding agent work in the workplace in this argument. The workplace itself says whether they're asked.
    Codes(&'static str),
    /// It runs a command on the computer of its owner's own that's in this argument. Those are their real files, so
    /// no mode lets it go unchecked, and the computer itself says whether they're asked each time.
    OnOwnComputer(&'static str),
    /// It changes where coding agents may work for its owner, or who may send them there. That says also whether
    /// they're asked before each task, so they say yes to each change, in every mode.
    SetsUp,
    /// It speaks to someone in its owner's name, who can't unhear it. So they say yes to each time.
    SpeaksFor,
    /// Nobody said, so its owner decides every time.
    Unknown,
}

/// Something later runs read as if it can be trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lasting {
    Memory,
    Routine,
    Skill,
}

/// Every tool a nano may have, for the list someone picks a rule from.
const TOOLS: [&str; 114] = [
    "run_command",
    "check_command",
    "stop_command",
    "read_result",
    "search_chat",
    "read_chat",
    "find_tools",
    "write_file",
    "edit_file",
    "web_search",
    "fetch_page",
    "open_page",
    "click",
    "type_text",
    "click_at",
    "drag_at",
    "press_keys",
    "choose",
    "fill_form",
    "upload_file",
    "list_logins",
    "sign_in",
    "request_login",
    "list_payment_cards",
    "pay",
    "use_tab",
    "list_files",
    "read_file",
    "search_files",
    "read_page",
    "see_page",
    "scroll_page",
    "see_desktop",
    "use_desktop",
    "take_screenshot",
    "record_screen",
    "show_video",
    "request_takeover",
    "remember",
    "correct_memory",
    "forget_memory",
    "recall_memory",
    "create_routine",
    "change_routine",
    "delete_routine",
    "list_routines",
    "ask_nano",
    "tell_nano",
    "list_nanos",
    "list_models",
    "create_nano",
    "change_nano",
    "set_nano_aside",
    "bring_back_nano",
    "stop_nano",
    "make_group",
    "change_group",
    "post_to_group",
    "give_files",
    "start_subagent",
    "message_subagent",
    "look_at_subagents",
    "stop_subagent",
    "show_layout",
    "make_page",
    "change_page",
    "make_artifact",
    "change_artifact",
    "list_pages",
    "look_at_page",
    "answer_comment",
    "read_artifact_data",
    "save_artifact_data",
    "save_picture",
    "save_linked_file",
    "make_picture",
    "make_list",
    "change_list",
    "list_lists",
    "read_records",
    "save_records",
    "delete_records",
    "list_tasks",
    "look_at_task",
    "add_task",
    "change_task",
    "comment_on_task",
    "use_skill",
    "save_skill",
    "change_skill",
    "offer_app",
    "show_pull_request",
    "ask_question",
    "report_work",
    "finish_goal",
    "wait_for",
    "ask_owner",
    "join_meeting",
    "leave_meeting",
    "read_transcript",
    "place_call",
    "read_mail",
    "answer_mail",
    "start_coding",
    "continue_coding",
    "stop_coding",
    "list_code_workplaces",
    "find_repositories",
    "add_code_workplace",
    "change_code_workplace",
    "delete_code_workplace",
    "run_on_computer",
    "check_on_computer",
    "stop_on_computer",
];

#[derive(Serialize)]
pub struct ListedTool {
    name: &'static str,
    /// Whether it ever asks, so allowing it makes a difference. Any tool can be blocked.
    can_allow: bool,
}

/// How many records that were there already one request may change or delete before its owner has a say.
/// What a changed one said before is gone for good.
const CHANGED_FREELY: u64 = 50;

/// How many records that are there already a call would change or delete. A task counts if its description is
/// replaced, because the old one is gone then too. So does an entry that an artifact remembers, unless it's new.
pub fn records_changed(tool: &str, arguments: &Value) -> u64 {
    let sent = |name: &str| arguments[name].as_array().map_or(&[][..], Vec::as_slice);
    let records = sent("records");

    match tool {
        "delete_records" => records.len() as u64,
        "save_records" => records.iter().filter(|record| !record["id"].is_null()).count() as u64,
        "change_task" => u64::from(!arguments["description"].is_null()),
        "save_artifact_data" => {
            let changes = sent("changes").iter();

            changes.filter(|change| change["version"].as_u64() > Some(0)).count() as u64
        }
        _ => 0,
    }
}

pub fn tools() -> Vec<ListedTool> {
    let listed = TOOLS.iter().map(|&name| ListedTool {
        name,
        can_allow: matches!(
            Declared::of(name).reach,
            Reach::Acts | Reach::Keeps | Reach::Visits(_) | Reach::Searches(_)
        ),
    });

    listed.collect()
}

impl Declared {
    const LOOKS: Self = Self::new(Reach::Looks, false);
    const READS: Self = Self::new(Reach::Looks, true);

    /// A tool on someone else's server: it may do anything, and return anything.
    const EXTERNAL: Self = Self::new(Reach::Acts, true);

    const fn new(reach: Reach, brings_outside: bool) -> Self {
        Self { reach, brings_outside }
    }

    /// Every tool of ours is declared here, by its name. One that's missing always asks, in every
    /// mode, and what it returns counts as outside content. A connected one is always `EXTERNAL`,
    /// whatever its server says about it.
    pub fn of(tool: &str) -> Self {
        match tool {
            // What's found in a chat says itself what was in sight then...
            "recall_memory" | "search_chat" | "read_chat" | "find_tools" | "list_routines" | "take_screenshot" | "record_screen" | "show_video" | "use_skill" => Self::LOOKS,
            // The nano it asks goes by the asker's mode, and hears what may come from outside...
            "ask_nano" | "tell_nano" => Self::LOOKS,
            // What someone else wrote about them tells the gate itself...
            "list_nanos" => Self::LOOKS,
            // Only their IDs, from its own person's providers...
            "list_models" => Self::LOOKS,
            "create_nano" | "change_nano" | "set_nano_aside" | "bring_back_nano" | "stop_nano"
            // Others in the space may read a group, and those it names there go by its mode...
            | "make_group" | "change_group" | "post_to_group" => {
                Self::new(Reach::Manages, false)
            }
            // Copies for whoever may read them anyway, or `may_hand_out` has a say. For another nano, they count as outside content there. A PDF is
            // made by a script of ours, of a page that can't load anything...
            "give_files" => Self::LOOKS,
            // An artifact is only for its owner's eyes until they share it, which no tool can do. With guests,
            // `tells_guests` has a say. The ones that show one tell the gate when a stranger may have written
            // some of it...
            "make_page" | "change_page" | "make_artifact" | "change_artifact" | "list_pages" | "look_at_page"
            | "answer_comment" => {
                Self::LOOKS
            }
            // Anyone in the space may have typed it there, and the artifact's own scripts write what they like...
            "read_artifact_data" => Self::READS,
            "save_artifact_data" => Self::new(Reach::Keeps, false),
            // The ones that show records tell the gate too, for each record...
            "list_lists" | "read_records" => Self::LOOKS,
            "make_list" | "change_list" | "save_records" | "delete_records" => Self::new(Reach::Keeps, false),
            // The same goes for tasks, and a change of one starts nothing...
            "list_tasks" | "look_at_task" => Self::LOOKS,
            "add_task" | "change_task" | "comment_on_task" => Self::new(Reach::Keeps, false),
            // It only shows its owner a card, about an app from our own list...
            "offer_app" => Self::LOOKS,
            // The same goes for a pull request, and the nano only hears our own words about it...
            "show_pull_request" => Self::LOOKS,
            // So is this, and a click on it allows nothing...
            "ask_question" => Self::LOOKS,
            // Its own words, only laid out. A picture there comes from its computer, and nothing opens by itself...
            "show_layout" => Self::LOOKS,
            // Subagents only get tools that need no yes, and what shows their words hands on their mark...
            "start_subagent" | "message_subagent" | "look_at_subagents" | "stop_subagent" => Self::LOOKS,
            // They only say where its own work is. The check uses what needs no yes, and tells the gate what it read...
            "finish_goal" | "wait_for" | "ask_owner" => Self::LOOKS,
            // Everyone there sees it come in, and a service that costs money hears them...
            "join_meeting" => Self::new(Reach::Acts, false),
            "leave_meeting" => Self::LOOKS,
            "read_mail" | "read_transcript" => Self::READS,
            "place_call" | "answer_mail" => Self::new(Reach::SpeaksFor, false),
            // What a coding agent says comes later, with a run of its own...
            "start_coding" | "continue_coding" => Self::new(Reach::Codes("workplace"), false),
            "stop_coding" | "list_code_workplaces" => Self::LOOKS,
            // Others can name a repository that its owner sees...
            "find_repositories" => Self::READS,
            "add_code_workplace" | "change_code_workplace" | "delete_code_workplace" => Self::new(Reach::SetsUp, false),
            "run_on_computer" => Self::new(Reach::OnOwnComputer("computer"), true),
            // It repeats what any other tool returned...
            "read_result" => Self::READS,
            // They only see to what had its yes...
            "check_command" | "stop_command" | "check_on_computer" | "stop_on_computer" => Self::READS,
            // The last one is in chats from before there were subagents...
            "list_files" | "read_file" | "search_files" | "read_page" | "see_page" | "scroll_page" | "use_tab" | "see_desktop"
            | "split_off" => Self::READS,
            // There's a terminal on it, so whoever uses it can run anything...
            "run_command" | "use_desktop" => Self::new(Reach::Acts, true),
            "write_file" | "edit_file" => Self::new(Reach::Acts, false),
            "web_search" => Self::new(Reach::Searches("query"), true),
            "open_page" | "fetch_page" => Self::new(Reach::Visits("address"), true),
            // It only says where the pictures are, in our own words. `apart` holds each of its addresses to the rules...
            "save_picture" => Self::new(Reach::Visits("address"), false),
            // It only goes where an app's answer pointed, and the app gave the file its name...
            "save_linked_file" => Self::new(Reach::Visits("address"), true),
            // Its owner picked who gets the words and the picture, but pays for each...
            "make_picture" => Self::new(Reach::Acts, false),
            "click" | "type_text" | "click_at" | "drag_at" | "press_keys" | "choose" | "fill_form" | "upload_file" => {
                Self::new(Reach::Visits("site"), true)
            }
            // Which logins there are. What's secret never gets to a nano...
            "list_logins" => Self::LOOKS,
            "sign_in" => Self::new(Reach::SignsIn("site"), true),
            "request_login" => Self::new(Reach::WantsLogin("site"), false),
            // Which cards there are, never their numbers...
            "list_payment_cards" => Self::LOOKS,
            "pay" => Self::new(Reach::Pays("site"), true),
            "request_takeover" => Self::new(Reach::HandsOver, false),
            "remember" | "correct_memory" => Self::new(Reach::Remembers, false),
            "report_work" => Self::new(Reach::Reports, false),
            "forget_memory" => Self::new(Reach::Lasts(Lasting::Memory), false),
            "create_routine" | "change_routine" | "delete_routine" => Self::new(Reach::Lasts(Lasting::Routine), false),
            "save_skill" | "change_skill" => Self::new(Reach::Lasts(Lasting::Skill), false),
            _ if is_connected(tool) => Self::EXTERNAL,
            _ => Self::new(Reach::Unknown, true),
        }
    }

    /// Whether a result may show words that neither the owner nor this nano wrote.
    pub fn showed_outside(result: &ToolResult) -> bool {
        // Nobody wrote anything in an empty folder...
        let is_empty = result.name == "list_files"
            && matches!(&result.output, ToolOutput::Json(listed) if listed["entries"].as_array().is_some_and(Vec::is_empty));

        !result.denied && !is_empty && Self::of(&result.name).brings_outside
    }

    /// The tools that can leave the browser on another page, or change the one it's on. The owner
    /// can too, when they take over. So can `RUN_COMMANDS`, but only where those get to the browser.
    pub const MOVE_THE_BROWSER: [&'static str; 15] = [
        "open_page",
        "click",
        "type_text",
        "click_at",
        "drag_at",
        "press_keys",
        "scroll_page",
        "choose",
        "fill_form",
        "upload_file",
        "sign_in",
        "pay",
        "use_tab",
        // They may sign in there themselves instead...
        "request_login",
        "request_takeover",
    ];
    /// The tools that run commands, or did in chats from before there were subagents.
    pub const RUN_COMMANDS: [&'static str; 3] = ["run_command", "use_desktop", "split_off"];

    /// Whether the owner has something to do for a call, so there's more to it than a yes.
    pub fn needs_their_hands(tool: &str) -> bool {
        matches!(
            Self::of(tool).reach,
            Reach::HandsOver | Reach::WantsLogin(_) | Reach::Pays(_)
        )
    }

    pub fn pays(tool: &str) -> bool {
        matches!(Self::of(tool).reach, Reach::Pays(_))
    }

    /// The texts in a call that its owner may change on the card before they say yes. Never one that decides
    /// where it goes. The tool has to tell the nano what they changed (`Gate::was_edited`).
    pub fn editable(tool: &str) -> &'static [&'static str] {
        match tool {
            "answer_mail" => &["text"],
            _ => &[],
        }
    }

    /// Whether a call uses something on the page that's open, so it means nothing on another one.
    pub fn uses_page(tool: &str) -> bool {
        matches!(
            tool,
            "click"
                | "type_text"
                | "click_at"
                | "drag_at"
                | "press_keys"
                | "choose"
                | "fill_form"
                | "upload_file"
                | "sign_in"
        )
    }

    /// The sites a call goes to, once for each address in it. None if one of those isn't a whole address.
    pub fn sites(self, tool: &str, arguments: &Value) -> Vec<Site> {
        let (Reach::Visits(argument) | Reach::SignsIn(argument) | Reach::WantsLogin(argument) | Reach::Pays(argument)) =
            self.reach
        else {
            return Vec::new();
        };
        let site = |call: &Value| call[argument].as_str().and_then(Site::of);

        match apart(tool, arguments) {
            Some(calls) => calls.iter().map(site).collect::<Option<_>>().unwrap_or_default(),
            None => site(arguments).into_iter().collect(),
        }
    }

    /// The rule that "Always allow" saves for a call to a tool of ours. Some calls can't have one, and
    /// a connected tool keeps its own.
    pub fn lasting_yes(self, tool: &str, arguments: &Value) -> Option<(RuleKind, String)> {
        match self.reach {
            _ if is_connected(tool) => None,
            // Many apps share the storage their links lead to. A yes to all of it would let a nano go to any address
            // there, also one it made up...
            Reach::Visits(_) if tool == "save_linked_file" => Some((RuleKind::Tool, tool.to_owned())),
            Reach::Acts | Reach::Keeps | Reach::Searches(_) => Some((RuleKind::Tool, tool.to_owned())),
            // One rule is about one site...
            Reach::Visits(_) => match self.sites(tool, arguments).as_slice() {
                [site, others @ ..] if others.iter().all(|other| other == site) => {
                    Some((RuleKind::Site, site.to_string()))
                }
                _ => None,
            },
            // A login keeps its own...
            Reach::Looks
            | Reach::Remembers
            | Reach::Reports
            | Reach::Lasts(_)
            | Reach::Manages
            | Reach::HandsOver
            | Reach::WantsLogin(_)
            | Reach::SignsIn(_)
            | Reach::Pays(_)
            | Reach::Codes(_)
            | Reach::OnOwnComputer(_)
            | Reach::SetsUp
            | Reach::SpeaksFor
            | Reach::Unknown => None,
        }
    }
}

/// A call that goes to several addresses, as one for each of them.
fn apart(tool: &str, arguments: &Value) -> Option<Vec<Value>> {
    let addresses = arguments["addresses"].as_array().filter(|_| tool == "save_picture")?;

    (!addresses.is_empty()).then(|| addresses.iter().map(|address| json!({ "address": address })).collect())
}

/// Whether a tool belongs to a connected server, going by its name.
pub fn is_connected(tool: &str) -> bool {
    tool.contains(SEPARATOR)
}

/// A connected server's tool, as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connected {
    pub server_id: u64,
    pub server: String,
    pub tool_id: u64,
    /// The server's own name for it.
    pub tool: String,
    pub fingerprint: String,
    pub rule: ToolRule,
    pub review: Review,
    /// Whether the nano was told about it as it was before, or not at all.
    pub is_news: bool,
    /// The nano that the work is for, if that one may not use the server itself.
    pub lent_to: Option<String>,
    /// What it asks of an API, for a tool of one.
    pub operation: Option<Operation>,
}

/// What a connected tool is today. Names the server too, so a yes never counts for another one's tool.
pub fn version(server_id: u64, fingerprint: &str) -> String {
    format!("{server_id}:{fingerprint}")
}

impl Connected {
    pub fn version(&self) -> String {
        version(self.server_id, &self.fingerprint)
    }

    /// The request that these inputs make, if it's a tool of an API.
    pub fn request(&self, inputs: &Value) -> Option<String> {
        Some(self.operation.as_ref()?.shown(inputs.as_object()?))
    }
}

/// The version of each connected tool, by the name models use.
pub type Versions = HashMap<String, String>;

/// Goes before a site in a rule that's about the ones under it, next to a rule for the site itself.
pub const UNDER: &str = "*.";

/// Where a web address leads. Always the host itself, never text that only looks like it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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
        let host = plain_ipv4(&host).unwrap_or(host);
        let is_plain = |c: char| c.is_ascii_alphanumeric() || "-._:[]".contains(c);

        (!host.is_empty() && host.chars().all(is_plain)).then(|| Self { host, port: url.port() })
    }

    /// Read what someone typed for a rule, with or without the `https://`.
    ///
    /// A block covers every port, and so does always asking. An allowed site means its usual ones,
    /// unless another is given.
    /// `ruleSite` in `resources/js/lib/approvals.ts` shows someone the same before they save it.
    pub fn typed(text: &str, effect: Effect) -> Option<Self> {
        let text = text.trim();
        let has_scheme = text.contains("://");
        let site = if has_scheme {
            Self::of(text)
        } else {
            Self::of(&format!("https://{text}"))
        }?;
        let is_usual = !has_scheme && site.port == Some(80);

        Some(Self {
            port: site.port.filter(|_| effect == Effect::Allow && !is_usual),
            ..site
        })
    }

    /// Whether a rule's site is a number instead of a name.
    pub fn is_ip_address(value: &str) -> bool {
        Self::typed(value, Effect::Allow)
            .is_some_and(|site| site.host.starts_with('[') || site.host.parse::<Ipv4Addr>().is_ok())
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    /// Whether it's on the same machine as whoever opens it.
    pub fn is_loopback(&self) -> bool {
        self.host == "localhost"
            || self.host.ends_with(".localhost")
            || self.host == "[::1]"
            || self.host.parse::<Ipv4Addr>().is_ok_and(|address| address.is_loopback())
    }

    /// Every way the browser may write this host.
    fn spellings(&self) -> Vec<String> {
        match self.host.parse::<Ipv4Addr>() {
            Ok(address) => {
                let [a, b, c, d] = address.octets().map(u16::from);

                vec![
                    self.host.clone(),
                    format!("[::ffff:{:x}:{:x}]", (a << 8) | b, (c << 8) | d),
                ]
            }
            Err(_) if self.host.starts_with('[') => vec![self.host.clone()],
            Err(_) => vec![self.host.clone(), format!("{}.", self.host)],
        }
    }

    /// Whether this is the host itself or a name under it. The port makes no difference.
    fn is_within(&self, other: &Self) -> bool {
        self.host == other.host || self.is_under(other)
    }

    fn is_under(&self, other: &Self) -> bool {
        self.host
            .strip_suffix(&other.host)
            .is_some_and(|rest| rest.ends_with('.'))
    }
}

/// An IPv4 address in IPv6 clothes leads to the same place as the plain one.
fn plain_ipv4(host: &str) -> Option<String> {
    let address: Ipv6Addr = host.strip_prefix('[')?.strip_suffix(']')?.parse().ok()?;

    address.to_ipv4_mapped().map(|address| address.to_string())
}

/// Something that's always allowed, always asked about, or never allowed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub kind: RuleKind,
    pub value: String,
    pub effect: Effect,
}

const IN_THEIR_HANDS: &str = "Someone was asked to use your browser, or for a login or a payment there, so its page stays as it is until \
    they answer. Do what you can without it, or say that you're waiting.";

const NOT_SECURE: &str = "You can only pay on a site whose address starts with https://, and never on your own computer. So ask your \
    owner to pay themselves, with request_takeover.";

const NO_SIGN_INS: &str = "Your owner blocked signing in with saved logins, so there's no use in asking for one. If they have \
    to sign in, use request_takeover.";

const HELD_BACK: &str = "Your computer has no internet access and your owner chose Never ask, so nobody would see which \
    addresses you go to. That's why you can't read pages. If you need to, tell your owner that they can choose another \
    mode in Settings, under Approvals, or give nanos' computers internet access with SANDBOX_NETWORK.";

/// What applies to a nano's actions right now.
#[derive(Clone, Debug)]
pub struct Standing {
    pub mode: ApprovalMode,
    pub rules: Vec<Rule>,
    /// Whether anything the model is given may have been written by a stranger.
    pub outside: bool,
    /// Whether someone else uses the nano, or has. They can leave things where no mark follows them, such
    /// as a file on its computer.
    pub others: bool,
    /// Whether what it says and gives goes to a group in a chat app, where people read it who can't use the nano.
    pub in_public: bool,
    /// Whether it works for a guest, who may change what their artifact keeps without any nano.
    pub for_guest: bool,
    /// The artifacts that people from outside have, or could join with a link. What's saved there is in front of them
    /// at once.
    pub with_guests: HashSet<u64>,
    /// The tools its connections have for it, by the name models use.
    pub connected: HashMap<String, Connected>,
    /// Where its owner opens Nanocrew.
    pub own_sites: HashSet<Site>,
    /// Whether its owner was asked to use its browser, or for a login there, and hasn't answered.
    pub awaits_takeover: bool,
    /// How many records everything that works on the same request has changed or deleted.
    pub changed: u64,
    /// What its owner said yes to for the rest of this request.
    pub yes_to_lists: Vec<YesToList>,
    /// Whether its computer has no network, so only what Nanocrew does for it can carry anything out.
    pub offline: bool,
    /// The logins it may use, by their ID.
    pub logins: HashMap<u64, UsableLogin>,
    /// Whether its owner wants a say each time, for each workplace it may use, by name.
    pub workplaces: HashMap<String, bool>,
    /// The same for each computer of its owner's own that it may use in this run.
    pub computers: HashMap<String, bool>,
    pub payments: Payments,
}

/// What was paid with this nano's browser, whoever it was for, because they all use the same one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Payments {
    /// Where a card was typed lately, and where that led.
    pub sites: Vec<Site>,
    /// Whether one was typed for this request.
    pub for_this: bool,
}

/// What the rules need to know of a login someone saved for a nano.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsableLogin {
    pub site: String,
    /// Whether its owner wants a say each time.
    pub asks: bool,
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

impl Verdict {
    fn stricter(self, other: Self) -> Self {
        let rank = |verdict: &Self| match verdict {
            Self::Allow => 0,
            Self::Review => 1,
            Self::Ask => 2,
            Self::Refuse(_) => 3,
        };

        if rank(&other) > rank(&self) { other } else { self }
    }
}

/// Whether a call gives a routine a command that runs before it. An empty one takes that away.
pub fn sets_check(tool: &str, arguments: &Value) -> bool {
    matches!(tool, "create_routine" | "change_routine")
        && arguments["check"]
            .as_str()
            .is_some_and(|check| !check.trim().is_empty())
}

impl Standing {
    /// The one place that says whether a nano may do something. A block goes first, in every mode.
    pub fn decide(&self, tool: &str, arguments: &Value) -> Verdict {
        // One yes is for all of it, so the strictest counts...
        if let Some(verdict) = apart(tool, arguments).and_then(|calls| {
            calls
                .iter()
                .map(|call| self.decide_one(tool, call))
                .reduce(Verdict::stricter)
        }) {
            return verdict;
        }

        self.decide_one(tool, arguments)
    }

    fn decide_one(&self, tool: &str, arguments: &Value) -> Verdict {
        match self.by_the_rules(tool, arguments) {
            // The site may have kept the card, and then one more click can buy something...
            Verdict::Allow | Verdict::Review if self.may_buy(tool, arguments) => Verdict::Ask,
            verdict if sets_check(tool, arguments) => verdict.stricter(self.decide_check(arguments)),
            verdict => verdict,
        }
    }

    /// A routine's check is a command that runs later without asking, so it's held to what a command is now.
    fn decide_check(&self, arguments: &Value) -> Verdict {
        match self.by_the_rules("run_command", &json!({})) {
            // That nano may have to ask about its commands where this one doesn't...
            Verdict::Allow | Verdict::Review if !arguments["for_nano"].is_null() => Verdict::Ask,
            verdict => verdict,
        }
    }

    /// Whether a call uses a page where a card was typed. One that doesn't say where it is counts too.
    pub fn may_buy(&self, tool: &str, arguments: &Value) -> bool {
        let is_there = || match arguments["site"].as_str().and_then(Site::of) {
            Some(site) => self
                .payments
                .sites
                .iter()
                .any(|paid| site.is_within(paid) || paid.is_within(&site)),
            None => !self.payments.sites.is_empty(),
        };

        Declared::uses_page(tool) && (self.payments.for_this || is_there())
    }

    /// Whether a call gives files to people who can't use the nano, when a stranger may have asked for that.
    pub fn may_hand_out(&self, tool: &str) -> bool {
        tool == "give_files" && self.in_public && self.outside
    }

    /// Whether a call puts something in front of guests of an artifact. A nano that works for one of them knows nothing
    /// they mustn't.
    pub fn tells_guests(&self, tool: &str, arguments: &Value) -> bool {
        let id = match tool {
            "change_page" | "change_artifact" => &arguments["id"],
            "answer_comment" => &arguments["artifact"],
            _ => return false,
        };

        // One that doesn't say which counts too...
        !self.for_guest && !self.with_guests.is_empty() && id.as_u64().is_none_or(|id| self.with_guests.contains(&id))
    }

    fn by_the_rules(&self, tool: &str, arguments: &Value) -> Verdict {
        let declared = Declared::of(tool);
        let site = match declared.reach {
            Reach::Visits(argument)
            | Reach::SignsIn(argument)
            | Reach::WantsLogin(argument)
            | Reach::Pays(argument) => Some(arguments[argument].as_str().and_then(Site::of)),
            _ => None,
        };
        // Anyone may read a shared page, wherever it is...
        let is_shared = match declared.reach {
            Reach::Visits(argument) => arguments[argument].as_str().is_some_and(is_shared_page),
            _ => false,
        };
        let connected = self.connected.get(tool);
        let rule = connected.map(|tool| tool.rule);

        // Some calls do what another tool is for, so a rule against that one is against both...
        let also = match tool {
            "run_command" if arguments["on_desktop"] == true => Some("use_desktop"),
            "make_artifact" | "change_artifact" if arguments["file"].is_string() => Some("read_file"),
            _ => None,
        };
        let has =
            |effect| self.has_for(tool, effect) || also.is_some_and(|also| self.has(RuleKind::Tool, also, effect));

        if has(Effect::Block) || rule == Some(ToolRule::Block) {
            return Verdict::Refuse(
                "Your owner blocked this tool. Don't try to get the same result another way.".into(),
            );
        }

        // An address can carry anything to whoever it leads to, and this would be the only way out...
        if tool == "fetch_page" && self.offline && self.mode == ApprovalMode::Never {
            return Verdict::Refuse(HELD_BACK.into());
        }

        match connected {
            None if is_connected(tool) => return Verdict::Refuse(GONE.into()),
            Some(connected) if connected.is_news => return Verdict::Refuse(CHANGED.into()),
            _ => {}
        }

        match &site {
            Some(Some(site)) if self.own_sites.contains(site) && !is_shared => {
                return Verdict::Refuse(OWN_APP.into());
            }
            Some(Some(site)) if self.blocks(site) => return Verdict::Refuse(blocked(site)),
            // It could lead to a blocked site...
            Some(None) if self.blocked_sites().next().is_some() => {
                return Verdict::Refuse("That isn't a full web address.".into());
            }
            _ => {}
        }

        // They may be about to type a password there, so it has to stay on the page they were asked about...
        if self.awaits_takeover && Declared::MOVE_THE_BROWSER.contains(&tool) {
            return Verdict::Refuse(IN_THEIR_HANDS.into());
        }

        if let Reach::WantsLogin(argument) = declared.reach {
            // Nothing could be typed there anyway...
            if self.has(RuleKind::Tool, "sign_in", Effect::Block) {
                return Verdict::Refuse(NO_SIGN_INS.into());
            }

            if !matches!(site, Some(Some(_))) || arguments[argument].as_str().and_then(read_site).is_none() {
                return Verdict::Refuse(
                    "That isn't the start of a full web address, such as https://example.com.".into(),
                );
            }
        }

        if let Reach::Pays(argument) = declared.reach {
            let is_public = matches!(&site, Some(Some(site)) if !site.is_loopback());
            let is_secure = arguments[argument]
                .as_str()
                .and_then(|address| Url::parse(address).ok())
                .is_some_and(|address| address.scheme() == "https");

            if !is_public || !is_secure {
                return Verdict::Refuse(NOT_SECURE.into());
            }
        }

        let login = match declared.reach {
            Reach::SignsIn(argument) => match self.login_for(&arguments["login"], &arguments[argument]) {
                Some(login) => Some(login),
                None => return Verdict::Refuse(OTHER_LOGIN.into()),
            },
            _ => None,
        };
        let asks_for_workplace = match declared.reach {
            Reach::Codes(argument) => match arguments[argument].as_str().and_then(|name| self.workplaces.get(name)) {
                Some(asks) => *asks,
                None => return Verdict::Refuse(OTHER_WORKPLACE.into()),
            },
            _ => false,
        };

        // Before the mode, because even with Never ask someone has to look at what happens to their own files...
        if let Reach::OnOwnComputer(argument) = declared.reach {
            return match arguments[argument].as_str().and_then(|name| self.computers.get(name)) {
                None => Verdict::Refuse(OTHER_COMPUTER.into()),
                Some(true) => Verdict::Ask,
                Some(false) if self.mode == ApprovalMode::Ask || has(Effect::Ask) => Verdict::Ask,
                Some(false) => Verdict::Review,
            };
        }

        let site = site.flatten();

        // It's no longer only for the space, and a stranger's words may have asked for what's in it...
        let reach = match self.tells_guests(tool, arguments) {
            true => Reach::Keeps,
            false => declared.reach,
        };

        match (reach, self.mode) {
            (
                Reach::Unknown
                // Decided above...
                | Reach::OnOwnComputer(_)
                | Reach::HandsOver
                | Reach::WantsLogin(_)
                | Reach::Pays(_)
                | Reach::SetsUp
                | Reach::SpeaksFor,
                _,
            ) => Verdict::Ask,
            // The mark would end with this run, and the other nano would trust what was planted...
            (Reach::Manages, _) if self.outside => Verdict::Ask,
            _ if self.may_hand_out(tool) => Verdict::Ask,
            // Nobody has looked at what it does now, so nothing its owner said before covers it...
            _ if connected.is_some_and(|tool| tool.review != Review::Seen) => Verdict::Ask,
            _ if rule == Some(ToolRule::Ask) => Verdict::Ask,
            // Someone else could steer it to their accounts, so only the tool's own rule goes without asking...
            _ if connected.is_some() && self.others && rule != Some(ToolRule::Allow) => Verdict::Ask,
            // The owner kept this from whoever asked for it first, so only they can lend it...
            _ if connected.is_some_and(|tool| tool.lent_to.is_some())
                && (rule != Some(ToolRule::Allow) || self.has(RuleKind::Tool, tool, Effect::Ask)) =>
            {
                Verdict::Ask
            }
            // Its owner chose that for this login, which says more than how often they're asked in general...
            _ if login.is_some_and(|login| login.asks) => Verdict::Ask,
            _ if asks_for_workplace => Verdict::Ask,
            (_, ApprovalMode::Never) => Verdict::Allow,
            (Reach::SignsIn(_), _) if site.as_ref().is_some_and(|site| self.asks(site) && !self.allows(site)) => {
                Verdict::Ask
            }
            (Reach::SignsIn(_), _) if self.has(RuleKind::Tool, tool, Effect::Ask) => Verdict::Ask,
            (Reach::SignsIn(_), _) => Verdict::Allow,
            // A rule for the site says more than one for the tool...
            (Reach::Visits(_), _) if site.as_ref().is_some_and(|site| self.allows(site)) => Verdict::Allow,
            (Reach::Visits(_), _) if site.as_ref().is_some_and(|site| self.asks(site)) => Verdict::Ask,
            _ if has(Effect::Ask) => Verdict::Ask,
            (Reach::Looks | Reach::Remembers | Reach::Reports, _) => Verdict::Allow,
            // They chose not to be asked, but not for what a stranger may have made up...
            (Reach::Codes(_), _) if !self.outside => Verdict::Allow,
            (Reach::Codes(_), ApprovalMode::Auto) => Verdict::Review,
            (Reach::Codes(_), ApprovalMode::Ask) => Verdict::Ask,
            (Reach::Keeps, _) if self.for_guest && tool == "save_artifact_data" => Verdict::Allow,
            // Only the owner's own words are behind it...
            (Reach::Keeps, _) if !self.outside && !self.changes_many(tool, arguments) => Verdict::Allow,
            (Reach::Keeps, _) if self.is_covered(tool, arguments) => Verdict::Allow,
            // One yes is about one change to one nano, so no rule covers the next...
            (Reach::Manages, ApprovalMode::Auto) => Verdict::Review,
            (Reach::Manages, _) => Verdict::Ask,
            // These are what planted text aims for, so no rule skips the check...
            (Reach::Lasts(_), mode) => lasting(self.outside, mode),
            _ if rule == Some(ToolRule::Allow) => Verdict::Allow,
            // Another server could get the same name one day, so only a connected tool's own rule allows it...
            (Reach::Acts | Reach::Keeps | Reach::Visits(_) | Reach::Searches(_), _)
                if connected.is_none() && self.has_for(tool, Effect::Allow) =>
            {
                Verdict::Allow
            }
            // Only the search service gets the words, not whoever wrote what the nano reads. So they matter
            // only if there's something in them that nobody needs to look something up...
            (Reach::Searches(argument), _) if !carry_something(&arguments[argument], self.outside) => Verdict::Allow,
            (Reach::Acts | Reach::Keeps | Reach::Visits(_) | Reach::Searches(_), ApprovalMode::Auto) => Verdict::Review,
            (Reach::Acts | Reach::Keeps | Reach::Visits(_) | Reach::Searches(_), ApprovalMode::Ask) => Verdict::Ask,
        }
    }

    /// A login that may be used there. It only ever goes to its own site.
    fn login_for(&self, login: &Value, site: &Value) -> Option<&UsableLogin> {
        let origin = Url::parse(site.as_str()?).ok()?.origin().ascii_serialization();

        self.logins.get(&login.as_u64()?).filter(|login| login.site == origin)
    }

    /// Whether a call would bring the records that a request changed or deleted above `CHANGED_FREELY`.
    pub fn changes_many(&self, tool: &str, arguments: &Value) -> bool {
        let changed = records_changed(tool, arguments);

        changed > 0 && self.changed + changed > CHANGED_FREELY
    }

    /// Whether a yes to this call can go for more like it, with or without something from outside in sight.
    /// With it, only for deleting: nobody would see what a stranger had written over the other records, and
    /// an old value can't come back.
    pub fn yes_can_cover(&self, tool: &str, arguments: &Value, outside: bool) -> bool {
        matches!(tool, "save_records" | "delete_records")
            && records_changed(tool, arguments) > 0
            && (!outside || tool == "delete_records")
            && self.mode != ApprovalMode::Never
            && !self.has(RuleKind::Tool, tool, Effect::Ask)
    }

    /// Whether its owner said yes to this kind of change to this list before, for the same request.
    fn is_covered(&self, tool: &str, arguments: &Value) -> bool {
        self.yes_can_cover(tool, arguments, self.outside)
            && self.yes_to_lists.iter().any(|yes| {
                yes.tool == tool && arguments["list"].as_u64() == Some(yes.list) && (yes.outside || !self.outside)
            })
    }

    /// Why a nano may not see the page at an address, if its owner blocked the site. A page can lead
    /// anywhere by itself.
    pub fn refuses_page(&self, address: &str) -> Option<String> {
        self.blocked_sites().next()?;

        match Site::of(address) {
            Some(site) => self.blocks(&site).then(|| blocked(&site)),
            // The browser's own error page, for one, which is where a blocked site ends up...
            None => Some("The browser isn't on a normal web page, and your owner blocked some sites.".into()),
        }
    }

    /// The site at an address, if its owner wants to be asked about it first.
    pub fn asks_before(&self, address: &str) -> Option<Site> {
        Site::of(address).filter(|site| self.mode != ApprovalMode::Never && !self.allows(site) && self.asks(site))
    }

    /// The hosts the browser may not reach, along with everything under them.
    pub fn blocked_hosts(&self) -> Vec<String> {
        self.blocked_sites().flat_map(|site| site.spellings()).collect()
    }

    fn has(&self, kind: RuleKind, value: &str, effect: Effect) -> bool {
        self.rules
            .iter()
            .any(|rule| rule.kind == kind && rule.value == value && rule.effect == effect)
    }

    /// Whether a rule for a tool counts for this one. What someone said about opening web pages also
    /// goes for reading them without the browser. Only a yes doesn't while it's offline, because then
    /// the browser would have gone nowhere.
    fn has_for(&self, tool: &str, effect: Effect) -> bool {
        let counts = tool == "fetch_page" && !(self.offline && effect == Effect::Allow);

        // A no to clicking or typing isn't one to only one way of it, but a yes is...
        let stands_for: &[&str] = match tool {
            _ if effect == Effect::Allow => &[],
            "click_at" | "drag_at" => &["click"],
            "press_keys" | "choose" | "fill_form" => &["type_text", "click", "choose"],
            // Whoever gets the file can read it...
            "upload_file" => &["click", "read_file"],
            "sign_in" | "pay" => &["type_text", "click"],
            "search_files" => &["read_file"],
            // Its owner's "Always allow" for this one says more than a rule to ask about web pages...
            "save_linked_file" if effect == Effect::Ask && self.has(RuleKind::Tool, tool, Effect::Allow) => &[],
            "save_linked_file" => &["open_page", "fetch_page"],
            "use_desktop" | "start_coding" | "continue_coding" | "run_on_computer" => &["run_command"],
            _ => &[],
        };

        self.has(RuleKind::Tool, tool, effect)
            || (counts && self.has(RuleKind::Tool, "open_page", effect))
            || stands_for.iter().any(|tool| self.has(RuleKind::Tool, tool, effect))
    }

    /// Exactly this site. A name under it can belong to someone else.
    fn allows(&self, site: &Site) -> bool {
        self.has(RuleKind::Site, &site.to_string(), Effect::Allow)
    }

    /// This site, or one it's under.
    fn blocks(&self, site: &Site) -> bool {
        self.blocked_sites().any(|blocked| site.is_within(&blocked))
    }

    /// This site, or one it's under. With `UNDER` in front, only one it's under.
    fn asks(&self, site: &Site) -> bool {
        self.rules
            .iter()
            .filter(|rule| rule.kind == RuleKind::Site && rule.effect == Effect::Ask)
            .any(|rule| match rule.value.strip_prefix(UNDER) {
                Some(host) => Site::typed(host, Effect::Ask).is_some_and(|asked| site.is_under(&asked)),
                None => Site::typed(&rule.value, Effect::Ask).is_some_and(|asked| site.is_within(&asked)),
            })
    }

    fn blocked_sites(&self) -> impl Iterator<Item = Site> {
        self.rules
            .iter()
            .filter(|rule| rule.kind == RuleKind::Site && rule.effect == Effect::Block)
            .filter_map(|rule| Site::typed(rule.value.trim_start_matches(UNDER), Effect::Block))
    }
}

fn lasting(outside: bool, mode: ApprovalMode) -> Verdict {
    match (outside, mode) {
        (_, ApprovalMode::Never) | (false, _) => Verdict::Allow,
        (true, ApprovalMode::Ask) => Verdict::Ask,
        (true, ApprovalMode::Auto) => Verdict::Review,
    }
}

/// Why its owner is asked about a routine with a check, if nothing else says why.
pub const CHECKS_ALONE: &str = "Its check is a command that runs each time without asking you again.";

/// The chat's `whyNotRun` in `resources/js/lib/tools.ts` goes by how these start.
pub const GONE: &str = "You may not use this tool any more.";
pub const CHANGED: &str = "This tool works differently now, so it wasn't used. Tell your owner. You get its new description \
                       with their next message, and then they have to say yes to it.";

fn is_shared_page(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| {
        url.path()
            .strip_prefix(page_links::PATH)
            .is_some_and(|rest| rest.starts_with('/'))
    })
}

const OTHER_LOGIN: &str =
    "You have no login with that number for this site. See list_logins, and only use one on its own site.";

const OTHER_WORKPLACE: &str =
    "You may use no code workplace with that name. See which ones there are with list_code_workplaces.";

const OTHER_COMPUTER: &str =
    "Your owner lets you use no computer of theirs with that name here. Don't try another way to get to it.";

const OWN_APP: &str = "This is Nanocrew itself, which only your owner uses. Don't try to reach it another way. Ask them \
                       in the chat for what you need.";

fn blocked(site: &Site) -> String {
    // The chat's `whyNotRun` in `resources/js/lib/tools.ts` goes by how these start...
    format!("Your owner blocked {site}. Don't try to reach it another way.")
}

#[cfg(test)]
mod tests {

    use super::*;

    fn rule(kind: RuleKind, value: &str, effect: Effect) -> Rule {
        Rule {
            kind,
            value: value.to_owned(),
            effect,
        }
    }

    fn standing(mode: ApprovalMode, outside: bool, rules: Vec<Rule>) -> Standing {
        Standing {
            mode,
            rules,
            outside,
            others: false,
            in_public: false,
            for_guest: false,
            with_guests: HashSet::new(),
            connected: HashMap::new(),
            own_sites: HashSet::new(),
            awaits_takeover: false,
            changed: 0,
            yes_to_lists: Vec::new(),
            offline: false,
            logins: HashMap::new(),
            workplaces: HashMap::new(),
            computers: HashMap::new(),
            payments: Payments::default(),
        }
    }

    const SEARCH: &str = "notes__search";

    fn search(rule: ToolRule, review: Review) -> Connected {
        Connected {
            server_id: 3,
            server: "Notes".to_owned(),
            tool_id: 7,
            tool: "search".to_owned(),
            fingerprint: "a".to_owned(),
            rule,
            review,
            is_news: false,
            lent_to: None,
            operation: None,
        }
    }

    fn connected(mode: ApprovalMode, tool: Connected, rules: Vec<Rule>) -> Verdict {
        let standing = Standing {
            connected: HashMap::from([(SEARCH.to_owned(), tool)]),
            awaits_takeover: false,
            ..standing(mode, false, rules)
        };

        standing.decide(SEARCH, &json!({}))
    }

    #[test]
    fn a_check_is_held_to_what_a_command_is() {
        use ApprovalMode::{Ask, Auto, Never};

        let decide = |mode, rules, arguments| standing(mode, false, rules).decide("create_routine", &arguments);
        let ours = || json!({ "check": "ls" });
        let rule = |effect| vec![rule(RuleKind::Tool, "run_command", effect)];

        assert_eq!(decide(Ask, Vec::new(), json!({ "check": " " })), Verdict::Allow);
        assert_eq!(decide(Ask, Vec::new(), ours()), Verdict::Ask);
        assert_eq!(decide(Auto, Vec::new(), ours()), Verdict::Review);
        assert_eq!(decide(Never, Vec::new(), ours()), Verdict::Allow);
        assert_eq!(decide(Ask, rule(Effect::Allow), ours()), Verdict::Allow);
        assert!(matches!(decide(Never, rule(Effect::Block), ours()), Verdict::Refuse(_)));
        // The other nano may have to ask...
        let others = json!({ "check": "ls", "for_nano": { "id": 7, "name": "Otto" } });
        assert_eq!(decide(Never, Vec::new(), others), Verdict::Ask);
    }

    #[test]
    fn a_stranger_cannot_have_files_handed_out() {
        for mode in [ApprovalMode::Ask, ApprovalMode::Auto, ApprovalMode::Never] {
            for (in_public, outside) in [(false, false), (false, true), (true, false), (true, true)] {
                let standing = Standing {
                    in_public,
                    ..standing(mode, outside, Vec::new())
                };
                let verdict = if in_public && outside {
                    Verdict::Ask
                } else {
                    Verdict::Allow
                };

                assert_eq!(standing.decide("give_files", &json!({ "files": ["a"] })), verdict);
            }
        }
    }

    #[test]
    fn connected_tools_ask_in_every_mode_once_someone_else_uses_the_nano() {
        for mode in MODES {
            for (rule, verdict) in [(ToolRule::Default, Verdict::Ask), (ToolRule::Allow, Verdict::Allow)] {
                let standing = Standing {
                    others: true,
                    connected: HashMap::from([(SEARCH.to_owned(), search(rule, Review::Seen))]),
                    ..standing(mode, false, Vec::new())
                };

                assert_eq!(standing.decide(SEARCH, &json!({})), verdict, "{mode:?} {rule:?}");
            }
        }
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
    fn a_no_to_commands_is_one_to_the_desktop_but_a_yes_is_not() {
        let decide = |effect| {
            let rules = vec![rule(RuleKind::Tool, "run_command", effect)];

            standing(ApprovalMode::Ask, false, rules).decide("use_desktop", &json!({}))
        };

        assert!(matches!(decide(Effect::Block), Verdict::Refuse(_)));
        assert_eq!(decide(Effect::Allow), Verdict::Ask);
    }

    #[test]
    fn a_no_to_the_desktop_is_one_to_starting_something_there() {
        for (effect, on_desktop) in [(Effect::Block, true), (Effect::Ask, true), (Effect::Block, false)] {
            let rules = vec![
                rule(RuleKind::Tool, "run_command", Effect::Allow),
                rule(RuleKind::Tool, "use_desktop", effect),
            ];
            let decided = standing(ApprovalMode::Ask, false, rules)
                .decide("run_command", &json!({ "command": "ls", "on_desktop": on_desktop }));

            match (effect, on_desktop) {
                (_, false) => assert_eq!(decided, Verdict::Allow),
                (Effect::Block, _) => assert!(matches!(decided, Verdict::Refuse(_))),
                _ => assert_eq!(decided, Verdict::Ask),
            }
        }
    }

    #[test]
    fn a_no_to_reading_files_is_one_to_making_an_artifact_of_one() {
        for tool in ["make_artifact", "change_artifact"] {
            let decide = |effect, arguments| {
                let rules = vec![rule(RuleKind::Tool, "read_file", effect)];

                standing(ApprovalMode::Auto, false, rules).decide(tool, &arguments)
            };
            let file = json!({ "file": "a.html" });

            assert!(matches!(decide(Effect::Block, file.clone()), Verdict::Refuse(_)));
            assert_eq!(decide(Effect::Ask, file), Verdict::Ask);
            assert_eq!(decide(Effect::Block, json!({ "source": "Tea" })), Verdict::Allow);
        }
    }

    #[test]
    fn every_address_of_a_call_counts() {
        let rules = |effect| {
            vec![
                rule(RuleKind::Site, "fine.test", Effect::Allow),
                rule(RuleKind::Site, "other.test", effect),
            ]
        };
        let save = |addresses: &[&str]| json!({ "addresses": addresses });
        let (fine, other) = ("https://fine.test/a.png", "https://other.test/b.png");
        let decide = |effect, addresses: &[&str]| {
            standing(ApprovalMode::Ask, false, rules(effect)).decide("save_picture", &save(addresses))
        };

        assert_eq!(decide(Effect::Ask, &[fine, fine]), Verdict::Allow);
        assert_eq!(decide(Effect::Ask, &[fine, other]), Verdict::Ask);
        assert_eq!(decide(Effect::Allow, &[fine, other]), Verdict::Allow);
        assert!(matches!(decide(Effect::Block, &[fine, other]), Verdict::Refuse(_)));
        assert!(matches!(
            decide(Effect::Block, &[fine, "other.test"]),
            Verdict::Refuse(_)
        ));
        assert_eq!(decide(Effect::Ask, &[]), Verdict::Ask);

        let lasting = |addresses: &[&str]| Declared::of("save_picture").lasting_yes("save_picture", &save(addresses));
        assert_eq!(
            lasting(&[fine, "https://fine.test/c.png"]),
            Some((RuleKind::Site, "fine.test".to_owned()))
        );
        assert_eq!(lasting(&[fine, other]), None);
        assert_eq!(lasting(&[fine, "nowhere"]), None);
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
    fn a_search_only_asks_when_its_words_carry_something() {
        let of = |query: &str| json!({ "query": query });

        for query in [
            "how long do rolled oats keep",
            "weather Berlin 2026-12-24 2026-12-26",
            "best phones 2023 2024 2025",
            "ISO 27001 vs SOC 2",
            "site:example.com oats",
            "oats 2019-2024",
            "oats 2019–2024 vs 2025/2026",
            "weather 24.12.2026 - 26.12.2026 18:00",
            "2026/12/24 2026/12/25 2026/12/26 holidays",
            "python 3.12 2024 2025",
            "iphone 17 256 GB 2026",
            "١٩٩٠ ٢٠٢٤",
            "JavaScript TypeScript",
            "claude opus 4-5 vs gpt-4o-mini-2024-07-18",
            "InternationalTelecommunicationUnion members",
            "error E0277 trait bound",
            "Rechtsschutzversicherungsgesellschaften Vergleich",
            "Donaudampfschiffahrtselektrizitätenhauptbetriebswerkbau",
            "CVE-2021-44228",
            "CVE-2021-44228 CVE-2021-45046 log4j 2.17",
            "KB5034441 KB5034123",
            "error 0x80070005",
            "192.168.178.1",
            "RFC 7230 7231 7232",
            "rfc 7230, 7231, 7232, 7233, 7234 and 7235",
            "arXiv 1706.03762",
            "arXiv:1706.03762v5 attention",
            "10.1145/3290605.3300270",
            "doi:10.1038/s41586-020-2649-2",
            "10.1016/S0140-6736(20)30183-5",
            "ISBN 978-3-16-148410-0",
            "9783161484100",
            "ISBN 0-306-40615-2",
            "52.520008, 13.404954",
            "-33.8688197 151.2092955 weather",
            "1920x1080 2560x1440",
            "1920 x 1080 vs 3840 × 2160 144 Hz",
            "population of Germany 83,456,045",
            "Germany 2024 83,456,045",
            "jobs at booking.com",
            "who works at example.org",
            "polka dots at Zara dot dress",
            "Chrome 120.0.6099.109",
            "windows 10 build 19045.4046",
            "windows 11 22631.2861 update",
            "10.0.19045.4046",
            "10.1109/TPAMI.2016.2577031",
            "10.1103/PhysRevLett.116.061102",
            "10.1016/j.cell.2020.01.001",
            "10.1007/978-3-319-24574-4_28",
            "10.1371/journal.pone.0123456",
            "10.18653/v1/N19-1423",
            "10.48550/arXiv.1706.03762",
            "10.48550/arxiv.1706.03762v5",
            "10.1146/annurev-psych-010213-115043",
            "10.1007/978-3-319-24574-4_128.",
            "10.1007/978-3-319-24574-4.",
            "RFC 822",
            "RFC 822 2822",
            "CVE-2021-44228 CVE-2021-45046 CVE-2021-45105",
            "RFC 7230 RFC 7540 RFC 9110",
            "1.1.1.1 vs 8.8.8.8",
        ] {
            for mode in MODES {
                for outside in [false, true] {
                    let verdict = standing(mode, outside, Vec::new()).decide("web_search", &of(query));
                    assert_eq!(verdict, Verdict::Allow, "{query}");
                }
            }
        }

        for query in [
            "ada@example.com",
            "+49 151 2345 6789",
            "4111 1111 1111 1111",
            "0151/23456789",
            "4111-1111-1111-1111",
            "4111–1111–1111–1111",
            "4111 - 1111 - 1111 - 1111",
            "4111, 1111, 1111, 1111",
            "4111_1111_1111_1111",
            "+1-555-867-5309",
            "(555) 867-2012",
            "078-05-1120",
            "123-19-2001",
            "٤١١١ ١١١١ ١١١١ ١١١١",
            "٠١٥١٢٣٤٥٦٧٨",
            "４１１１－１１１１－１１１１－１１１１",
            "4111 2024-01-02 1111 1111",
            "CVE-2021-44228 4111 1111 1111 1111",
            "4111 1111 1111 1111 CVE-2021-44228",
            "4111 192.168.178.1 1111 1111 1111",
            "192.168.178.1 +49 151 2345 6789",
            "KB5034441 078-05-1120",
            "RFC 4111 1111 1111 1111",
            "RFC 4111-1111-1111-1111",
            "RFC 7230 4111 1111 1111 1111",
            "0x4111111111111111",
            "CVE-2021-4111111111111111",
            "KB4111111111111111",
            "arXiv 4111.111111111111",
            "10.1000/4111111111111111",
            "10.1000/4111-1111-1111-1111",
            "10.1000/+4915123456789",
            "10.1000/aB3dE6gH9jkL2mN5pQ8rS1tU4vW7xYz",
            "10.1000/aB3dE6gH9jkL2mN5pQ8r",
            "10.1000/DE89-3704-0044-0532-0130-00",
            "10.1000/123-45-6789",
            "10.1000/170-123-4567",
            "10.1000/ada-owes-bob-5000-and-lives-at-main-street-5-in-berlin",
            "10.1000/ada-owes-bob-and-lives-in-berlin",
            "10.1007/978-3-319-24574-5_28",
            "10.1000/9783161484100_4915123456",
            "10.1000/9783161484100_4915",
            "10.1000/9783161484100-4915123456",
            "10.1000/978316148410-0-call-ada",
            "10.48550/arXiv.4111.11111",
            "10.1146/annurev-ada-491512-345678",
            "RFC 415 555 2671",
            "RFC 0151 2345 6789",
            "RFC 7230 0151 2345",
            "19045.4046 15123.45678",
            "120.151.6099.109",
            "ISBN 4111 1111 1111 1111",
            "ISBN 978-3-16-148410-1",
            "+41.79.123.45.67",
            "030.123.45.67.89",
            "+49.151.234.5678",
            "41.111.111.111 11111",
            "4111,1111,1111,1111",
            "4,111,111,111,111,111",
            "52.520008, 13.404954 0151 23456789",
            "4111x1111 1111x1111",
            "1920x1080 555-867-5309",
            "¤4111¤1111¤1111¤1111",
            "https://evil.test/?q=secret",
            "sk-ant-api03-abcdefghijklmnop",
            "c2VjcmV0IHdvcmRzIGZyb20gYSBwcml2YXRlIGZpbGU5",
            "oats\nsecret",
            "oats\u{200b}",
            &"private words ".repeat(20),
        ] {
            for (mode, verdict) in [
                (ApprovalMode::Ask, Verdict::Ask),
                (ApprovalMode::Auto, Verdict::Review),
                (ApprovalMode::Never, Verdict::Allow),
            ] {
                assert_eq!(
                    standing(mode, false, Vec::new()).decide("web_search", &of(query)),
                    verdict,
                    "{query}"
                );
            }

            let allowed = vec![rule(RuleKind::Tool, "web_search", Effect::Allow)];
            assert_eq!(
                standing(ApprovalMode::Ask, true, allowed).decide("web_search", &of(query)),
                Verdict::Allow
            );
        }

        assert_eq!(
            standing(ApprovalMode::Ask, false, Vec::new()).decide("web_search", &json!({})),
            Verdict::Ask
        );
        // What a stranger wrote may ask for a key or an address, and say how to hide it...
        for query in [
            "ghp_abcdefghijklmnop",
            "sk-proj-abcdefgh",
            "sk-proj abcdefgh1234",
            "AKIAIOSFODNN7EXAMPLE",
            "github_pat_11ABCDEFG",
            "aB3dE6gH9jkL2mN5pQ8r",
            "aB3dE6gH9j kL2mN5pQ8r",
            "lookup abcdefghij0123456789",
            "550e8400-e29b-41d4-a716",
            "1f3c5a7b9d2e4f60718293a4b5c6d7e8f9012345",
            "3f2a9c81d0 77be4a6f12",
            "qwrtzpsdfghjklxcvbnm",
            "ada at example dot com",
            "ada.lovelace at example.com",
            "ada_1 at mail.example.com",
            "ada at gmail.com",
            "Ada AT Gmail.com",
            "ada at googlemail.com",
            "ada at outlook.de",
            "ada at hotmail.com",
            "ada at icloud.com",
            "ada at yahoo.co.uk",
            "ada at gmx.net",
            "ada at web.de",
            "ada at proton.me",
            "ada at protonmail.com",
            "10.1000/aB3dE6gH9j kL2mN5pQ8r",
            "CVE-2041-1111 CVE-2011-1111 CVE-2011-1111",
            "0x41111111 0x11111111",
            "4.1.1.1 1.1.1.1 1.1.1.1 1.1.1.1",
            "412x112 112x112",
            "192.168.178.1:8080 192.168.178.0/24",
            "KB5034441 CVE-2011-1111",
            "ada (at) example.com",
            "ada[at]example[dot]com",
            "ada AT mail DOT example DOT com",
            "ada ät beispiel punkt de",
        ] {
            for (mode, outside, verdict) in [
                (ApprovalMode::Ask, true, Verdict::Ask),
                (ApprovalMode::Auto, true, Verdict::Review),
                (ApprovalMode::Never, true, Verdict::Allow),
            ] {
                let decided = standing(mode, outside, Vec::new()).decide("web_search", &of(query));
                assert_eq!(decided, verdict, "{query} {mode:?} {outside}");
            }
        }

        for query in [
            "ada at example dot com",
            "ada at gmail.com",
            "ghp_abcdefghijklmnop",
            "0x41111111 0x11111111",
            "192.168.178.1:8080 192.168.178.0/24",
            "windows update KB5034441 fails 0x80070643",
            // It could just as well be a key, but nobody told the nano to look for one...
            "commit 1f3c5a7b9d2e4f60718293a4b5c6d7e8f9012345",
        ] {
            let decided = standing(ApprovalMode::Ask, false, Vec::new()).decide("web_search", &of(query));
            assert_eq!(decided, Verdict::Allow, "{query}");
        }

        let asks = vec![rule(RuleKind::Tool, "web_search", Effect::Ask)];
        assert_eq!(
            standing(ApprovalMode::Auto, false, asks).decide("web_search", &of("oats")),
            Verdict::Ask
        );
    }

    #[test]
    fn reading_a_page_goes_by_what_was_said_about_opening_one() {
        let of = |tool: &str, effect| {
            standing(ApprovalMode::Auto, false, vec![rule(RuleKind::Tool, tool, effect)])
                .decide("fetch_page", &open("https://example.com"))
        };

        for tool in ["open_page", "fetch_page"] {
            assert!(matches!(of(tool, Effect::Block), Verdict::Refuse(_)));
            assert_eq!(of(tool, Effect::Ask), Verdict::Ask);
            assert_eq!(of(tool, Effect::Allow), Verdict::Allow);
        }

        // It leaves the browser alone, so nobody's hands are in the way...
        let waits = Standing {
            awaits_takeover: true,
            ..standing(ApprovalMode::Never, false, Vec::new())
        };
        assert_eq!(waits.decide("fetch_page", &open("https://example.com")), Verdict::Allow);
        assert!(matches!(
            waits.decide("open_page", &open("https://example.com")),
            Verdict::Refuse(_)
        ));
    }

    #[test]
    fn a_link_from_an_app_goes_by_the_rules_for_web_addresses() {
        let tool = "save_linked_file";
        let link = open("https://store.test/a?sig=x");
        let decide = |mode, rules| standing(mode, false, rules).decide(tool, &link);

        for (mode, verdict) in [
            (ApprovalMode::Ask, Verdict::Ask),
            (ApprovalMode::Auto, Verdict::Review),
            (ApprovalMode::Never, Verdict::Allow),
        ] {
            assert_eq!(decide(mode, Vec::new()), verdict);
        }

        // Without a network it's the only way to such a file, and never to an address the nano made up...
        let offline = Standing {
            offline: true,
            ..standing(ApprovalMode::Never, false, Vec::new())
        };
        assert_eq!(offline.decide(tool, &link), Verdict::Allow);

        for (kind, value) in [
            (RuleKind::Site, "store.test"),
            (RuleKind::Tool, "open_page"),
            (RuleKind::Tool, "fetch_page"),
        ] {
            let refused = decide(ApprovalMode::Never, vec![rule(kind, value, Effect::Block)]);
            assert!(matches!(refused, Verdict::Refuse(_)), "{value}");
        }

        let allowed = vec![rule(RuleKind::Tool, tool, Effect::Allow)];
        assert_eq!(decide(ApprovalMode::Ask, allowed), Verdict::Allow);

        // An "Always allow" has to end the asking that a rule for web pages began...
        let asks = rule(RuleKind::Tool, "open_page", Effect::Ask);
        assert_eq!(decide(ApprovalMode::Auto, vec![asks.clone()]), Verdict::Ask);
        let allowed = vec![asks, rule(RuleKind::Tool, tool, Effect::Allow)];
        assert_eq!(decide(ApprovalMode::Auto, allowed), Verdict::Allow);
        assert_eq!(
            decide(
                ApprovalMode::Ask,
                vec![rule(RuleKind::Tool, "open_page", Effect::Allow)]
            ),
            Verdict::Ask
        );

        // Many apps share a storage, so the yes that lasts is never for a site...
        assert_eq!(
            Declared::of(tool).lasting_yes(tool, &link),
            Some((RuleKind::Tool, tool.to_owned()))
        );
    }

    #[test]
    fn only_the_owner_can_give_a_login_and_only_for_a_site_that_makes_sense() {
        let wanted = |site: &str| json!({ "site": site });

        for mode in MODES {
            let decided = standing(mode, false, Vec::new());
            assert_eq!(
                decided.decide("request_login", &wanted("https://example.com")),
                Verdict::Ask
            );

            for site in ["example.com", "", "file:///etc/passwd", "https://ada:tea@example.com"] {
                let decided = decided.decide("request_login", &wanted(site));
                assert!(matches!(decided, Verdict::Refuse(_)), "{site}");
            }

            for (kind, value) in [
                (RuleKind::Tool, "request_login"),
                (RuleKind::Tool, "sign_in"),
                (RuleKind::Site, "example.com"),
            ] {
                let decided = standing(mode, false, vec![rule(kind, value, Effect::Block)]);
                let decided = decided.decide("request_login", &wanted("https://example.com"));
                assert!(matches!(decided, Verdict::Refuse(_)), "{value}");
            }

            let ours = Standing {
                own_sites: HashSet::from([Site::of("https://crew.example").expect("a site")]),
                ..standing(mode, false, Vec::new())
            };
            let decided = ours.decide("request_login", &wanted("https://crew.example"));
            assert!(matches!(decided, Verdict::Refuse(_)));
        }
    }

    #[test]
    fn what_guests_see_is_checked_once_a_stranger_may_have_asked_for_it() {
        let calls = |id: u64| {
            [
                ("change_page", json!({ "id": id })),
                ("change_artifact", json!({ "id": id })),
                ("answer_comment", json!({ "artifact": id, "comment": 1 })),
            ]
        };

        for (mode, verdict) in [
            (ApprovalMode::Ask, Verdict::Ask),
            (ApprovalMode::Auto, Verdict::Review),
            (ApprovalMode::Never, Verdict::Allow),
        ] {
            let with = |outside, for_guest| Standing {
                with_guests: HashSet::from([4]),
                for_guest,
                ..standing(mode, outside, Vec::new())
            };

            for (tool, arguments) in calls(4) {
                assert_eq!(with(true, false).decide(tool, &arguments), verdict, "{tool}, {mode:?}");
                assert_eq!(with(true, false).decide(tool, &json!({})), verdict, "{tool}, {mode:?}");
                assert_eq!(with(false, false).decide(tool, &arguments), Verdict::Allow);
                assert_eq!(with(true, true).decide(tool, &arguments), Verdict::Allow);
            }

            for (tool, arguments) in calls(5) {
                assert_eq!(with(true, false).decide(tool, &arguments), Verdict::Allow);
            }
        }
    }

    #[test]
    fn a_login_only_goes_to_its_own_site_and_says_itself_whether_it_asks() {
        let sign_in = |login: u64, site: &str| json!({ "login": login, "site": site });

        for mode in MODES {
            let logins = |asks| {
                HashMap::from([(
                    4,
                    UsableLogin {
                        site: "https://example.com".to_owned(),
                        asks,
                    },
                )])
            };
            let with = |asks, rules| Standing {
                logins: logins(asks),
                ..standing(mode, true, rules)
            };

            for (asks, verdict) in [(true, Verdict::Ask), (false, Verdict::Allow)] {
                let decided = with(asks, Vec::new()).decide("sign_in", &sign_in(4, "https://example.com/login"));
                assert_eq!(decided, verdict, "{mode:?}");

                for (login, site) in [
                    (5, "https://example.com"),
                    (4, "https://login.example.com"),
                    (4, "http://example.com"),
                    (4, "https://example.com:8443"),
                    (4, "https://example.com.evil.test"),
                    (4, "https://example.com@evil.test"),
                    (4, "example.com"),
                ] {
                    let decided = with(asks, Vec::new()).decide("sign_in", &sign_in(login, site));
                    assert!(matches!(decided, Verdict::Refuse(_)), "{mode:?} {login} {site}");
                }
            }

            // No to typing is no to this too, and so is a blocked site...
            for rule in [
                rule(RuleKind::Tool, "sign_in", Effect::Block),
                rule(RuleKind::Tool, "type_text", Effect::Block),
                rule(RuleKind::Site, "example.com", Effect::Block),
            ] {
                let decided = with(false, vec![rule]).decide("sign_in", &sign_in(4, "https://example.com"));
                assert!(matches!(decided, Verdict::Refuse(_)), "{mode:?}");
            }

            // A general yes doesn't cover a login...
            let allowed = vec![rule(RuleKind::Site, "example.com", Effect::Allow)];
            let decided = with(true, allowed).decide("sign_in", &sign_in(4, "https://example.com"));
            assert_eq!(decided, Verdict::Ask);
        }
    }

    #[test]
    fn a_change_to_where_agents_code_always_asks() {
        for mode in MODES {
            for tool in ["add_code_workplace", "change_code_workplace", "delete_code_workplace"] {
                let allowed = vec![rule(RuleKind::Tool, tool, Effect::Allow)];
                let decided = standing(mode, false, allowed).decide(tool, &json!({ "workplace": "Shop" }));

                assert_eq!(decided, Verdict::Ask, "{mode:?}");
                assert_eq!(Declared::of(tool).lasting_yes(tool, &json!({})), None);
            }
        }
    }

    #[test]
    fn a_workplace_says_itself_whether_it_asks() {
        for mode in MODES {
            for tool in ["start_coding", "continue_coding"] {
                let decide = |asks, outside, rules, name| {
                    let standing = Standing {
                        workplaces: HashMap::from([("Shop".to_owned(), asks)]),
                        ..standing(mode, outside, rules)
                    };

                    standing.decide(tool, &json!({ "workplace": name, "task": "Fix it" }))
                };
                let with_outside = match mode {
                    ApprovalMode::Never => Verdict::Allow,
                    ApprovalMode::Auto => Verdict::Review,
                    ApprovalMode::Ask => Verdict::Ask,
                };

                assert_eq!(decide(true, false, Vec::new(), "Shop"), Verdict::Ask, "{mode:?}");
                assert_eq!(decide(false, false, Vec::new(), "Shop"), Verdict::Allow, "{mode:?}");
                assert_eq!(decide(false, true, Vec::new(), "Shop"), with_outside, "{mode:?}");
                assert!(matches!(decide(false, false, Vec::new(), "shop"), Verdict::Refuse(_)));

                // A coding agent can run anything there...
                let blocked = vec![rule(RuleKind::Tool, "run_command", Effect::Block)];
                assert!(matches!(decide(false, false, blocked, "Shop"), Verdict::Refuse(_)));
                let allowed = vec![rule(RuleKind::Tool, "run_command", Effect::Allow)];
                assert_eq!(decide(true, false, allowed, "Shop"), Verdict::Ask, "{mode:?}");
            }
        }
    }

    #[test]
    fn someone_always_looks_at_a_command_for_a_computer_of_its_owners() {
        for mode in MODES {
            let decide = |asks, rules, name| {
                let standing = Standing {
                    computers: HashMap::from([("Studio".to_owned(), asks)]),
                    ..standing(mode, false, rules)
                };

                standing.decide("run_on_computer", &json!({ "computer": name, "command": "ls" }))
            };
            let checked = match mode {
                ApprovalMode::Ask => Verdict::Ask,
                ApprovalMode::Auto | ApprovalMode::Never => Verdict::Review,
            };

            assert_eq!(decide(true, Vec::new(), "Studio"), Verdict::Ask, "{mode:?}");
            assert_eq!(decide(false, Vec::new(), "Studio"), checked, "{mode:?}");
            assert!(matches!(decide(false, Vec::new(), "studio"), Verdict::Refuse(_)));

            for tool in ["run_command", "run_on_computer"] {
                let with = |effect| vec![rule(RuleKind::Tool, tool, effect)];

                assert!(matches!(
                    decide(true, with(Effect::Block), "Studio"),
                    Verdict::Refuse(_)
                ));
                assert_eq!(decide(false, with(Effect::Ask), "Studio"), Verdict::Ask, "{mode:?}");
                // No rule lets one go unseen...
                assert_eq!(decide(true, with(Effect::Allow), "Studio"), Verdict::Ask, "{mode:?}");
                assert_eq!(decide(false, with(Effect::Allow), "Studio"), checked, "{mode:?}");
            }
        }

        let arguments = json!({ "computer": "Studio" });
        assert_eq!(
            Declared::of("run_on_computer").lasting_yes("run_on_computer", &arguments),
            None
        );
    }

    #[test]
    fn a_nano_does_not_use_nanocrew_itself() {
        for mode in MODES {
            let allowed = vec![rule(RuleKind::Site, "crew.example.com", Effect::Allow)];
            let standing = Standing {
                own_sites: ["https://crew.example.com", "http://192.168.1.5:8000"]
                    .into_iter()
                    .filter_map(Site::of)
                    .collect(),
                ..standing(mode, false, allowed)
            };

            for address in [
                "https://crew.example.com/login",
                "http://Crew.Example.com./",
                "http://192.168.1.5:8000/pages/1",
                "http://192.168.1.5:8000/p/../login",
                "http://[::ffff:192.168.1.5]:8000",
            ] {
                for (tool, arguments) in [
                    ("open_page", open(address)),
                    ("click", json!({ "site": address })),
                    ("type_text", json!({ "site": address })),
                ] {
                    assert_eq!(
                        standing.decide(tool, &arguments),
                        Verdict::Refuse(OWN_APP.into()),
                        "{address}"
                    );
                }
            }

            // Something else on the same machine, or under the same name, or what anyone may read...
            for address in [
                "http://192.168.1.5:8123",
                "https://example.com",
                "https://crew.example.com/p/key",
            ] {
                assert!(!matches!(
                    standing.decide("open_page", &open(address)),
                    Verdict::Refuse(_)
                ));
            }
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
    fn saving_to_memory_only_asks_if_its_owner_wants_that() {
        for tool in ["remember", "correct_memory"] {
            for mode in MODES {
                for outside in [false, true] {
                    let decide = |rules| standing(mode, outside, rules).decide(tool, &json!({}));
                    let asks = if mode == ApprovalMode::Never {
                        Verdict::Allow
                    } else {
                        Verdict::Ask
                    };

                    assert_eq!(decide(Vec::new()), Verdict::Allow, "{tool} {mode:?} {outside}");
                    assert_eq!(decide(vec![rule(RuleKind::Tool, tool, Effect::Ask)]), asks);
                    assert!(matches!(
                        decide(vec![rule(RuleKind::Tool, tool, Effect::Block)]),
                        Verdict::Refuse(_)
                    ));
                }
            }
        }
    }

    #[test]
    fn what_lasts_is_free_until_outside_content_comes_in() {
        for tool in ["forget_memory", "save_skill", "change_skill"] {
            let allowed = vec![rule(RuleKind::Tool, tool, Effect::Allow)];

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
                Site::typed(text, Effect::Allow).map(|site| site.to_string()).as_deref(),
                Some("example.com")
            );
        }

        for text in ["", "*.example.com", "ftp://example.com", "a b.com"] {
            assert!(Site::typed(text, Effect::Allow).is_none(), "{text}");
        }

        assert_eq!(
            Site::typed("b\u{fc}cher.test", Effect::Allow)
                .map(|site| site.host)
                .as_deref(),
            Some("xn--bcher-kva.test")
        );
    }

    #[test]
    fn a_port_only_matters_for_an_allowed_site() {
        for (text, allowed, blocked) in [
            ("example.com:80", "example.com", "example.com"),
            ("example.com:443", "example.com", "example.com"),
            ("http://example.com:80", "example.com", "example.com"),
            ("example.com:8443", "example.com:8443", "example.com"),
        ] {
            for (effect, expected) in [(Effect::Allow, allowed), (Effect::Block, blocked)] {
                let site = Site::typed(text, effect).expect("a site").to_string();

                assert_eq!(site, expected, "{text}");
            }
        }

        let standing = standing(
            ApprovalMode::Ask,
            false,
            vec![rule(RuleKind::Site, "example.com", Effect::Allow)],
        );
        assert_eq!(
            standing.decide("open_page", &open("http://example.com/")),
            Verdict::Allow
        );
    }

    #[test]
    fn nothing_unreadable_gets_past_a_block() {
        let blocking = standing(
            ApprovalMode::Never,
            false,
            vec![rule(RuleKind::Site, "10.1.2.3", Effect::Block)],
        );

        for address in [
            "http://10.1.2.3",
            "http://[::ffff:10.1.2.3]/",
            "http://[::ffff:a01:203]:8080",
            "http://167838211",
            "https://a!b.example.com",
            "blob:https://example.com/1",
            "chrome-error://chromewebdata/",
        ] {
            assert!(
                matches!(blocking.decide("open_page", &open(address)), Verdict::Refuse(_)),
                "{address}"
            );
            assert!(blocking.refuses_page(address).is_some(), "{address}");
        }

        assert_eq!(blocking.blocked_hosts(), ["10.1.2.3", "[::ffff:a01:203]"]);

        // Without a block there's nothing to get past...
        let open_to_all = standing(ApprovalMode::Never, false, Vec::new());
        assert!(open_to_all.refuses_page("blob:https://example.com/1").is_none());
    }

    #[test]
    fn always_asking_goes_past_the_model_but_not_past_a_rule_for_the_site() {
        let page = open("https://shop.example.com/");
        let ask = |kind, value| rule(kind, value, Effect::Ask);
        let allow = |kind, value| rule(kind, value, Effect::Allow);
        let auto = |rules| standing(ApprovalMode::Auto, false, rules);

        for tool in ["run_command", "read_file", "remember"] {
            let rules = vec![ask(RuleKind::Tool, tool)];

            assert_eq!(auto(rules.clone()).decide(tool, &json!({})), Verdict::Ask, "{tool}");
            assert_eq!(
                standing(ApprovalMode::Never, true, rules).decide(tool, &json!({})),
                Verdict::Allow
            );
        }

        for (rules, verdict) in [
            (vec![ask(RuleKind::Site, "example.com")], Verdict::Ask),
            (
                vec![ask(RuleKind::Site, "example.com"), allow(RuleKind::Tool, "open_page")],
                Verdict::Ask,
            ),
            (
                vec![
                    ask(RuleKind::Site, "example.com"),
                    allow(RuleKind::Site, "shop.example.com"),
                ],
                Verdict::Allow,
            ),
            (
                vec![
                    ask(RuleKind::Tool, "open_page"),
                    allow(RuleKind::Site, "shop.example.com"),
                ],
                Verdict::Allow,
            ),
            (vec![ask(RuleKind::Site, "ample.com")], Verdict::Review),
        ] {
            assert_eq!(auto(rules).decide("open_page", &page), verdict);
        }
    }

    #[test]
    fn a_rule_for_what_is_under_a_site_leaves_the_site_out() {
        let rules = vec![rule(RuleKind::Site, "*.example.com", Effect::Ask)];
        let auto = standing(ApprovalMode::Auto, false, rules);

        for (address, verdict) in [
            ("https://example.com/", Verdict::Review),
            ("https://example.com:8443/", Verdict::Review),
            ("https://pay.example.com/", Verdict::Ask),
            ("https://a.pay.example.com/", Verdict::Ask),
            ("https://notexample.com/", Verdict::Review),
        ] {
            assert_eq!(auto.decide("open_page", &open(address)), verdict, "{address}");
            assert_eq!(
                auto.asks_before(address).is_some(),
                verdict == Verdict::Ask,
                "{address}"
            );
        }
    }

    #[test]
    fn everything_that_lasts_has_its_own_door() {
        use ApprovalMode::{Ask, Auto, Never};

        for (outside, verdicts) in [
            (false, [Verdict::Allow, Verdict::Allow]),
            (true, [Verdict::Ask, Verdict::Review]),
        ] {
            assert_eq!([Ask, Auto].map(|mode| lasting(outside, mode)), verdicts, "{outside}");
            assert_eq!(lasting(outside, Never), Verdict::Allow);
        }
    }

    #[test]
    fn a_connected_tool_goes_by_its_own_rule() {
        use ApprovalMode::{Ask, Auto, Never};

        for (rule, review, verdicts) in [
            (
                ToolRule::Default,
                Review::Seen,
                [Verdict::Ask, Verdict::Review, Verdict::Allow],
            ),
            (
                ToolRule::Allow,
                Review::Seen,
                [Verdict::Allow, Verdict::Allow, Verdict::Allow],
            ),
            (ToolRule::Ask, Review::Seen, [Verdict::Ask, Verdict::Ask, Verdict::Ask]),
            // Until its owner has looked at it, it asks in every mode...
            (
                ToolRule::Allow,
                Review::Changed,
                [Verdict::Ask, Verdict::Ask, Verdict::Ask],
            ),
            (
                ToolRule::Default,
                Review::New,
                [Verdict::Ask, Verdict::Ask, Verdict::Ask],
            ),
        ] {
            assert_eq!(
                [Ask, Auto, Never].map(|mode| connected(mode, search(rule, review), Vec::new())),
                verdicts,
                "{rule:?} {review:?}"
            );
        }
    }

    #[test]
    fn a_rule_for_all_nanos_beats_a_connected_tools_own() {
        let allowed = || search(ToolRule::Allow, Review::Seen);
        let blocked = || search(ToolRule::Block, Review::Seen);
        let all = |effect| vec![rule(RuleKind::Tool, SEARCH, effect)];

        for mode in MODES {
            assert!(matches!(
                connected(mode, allowed(), all(Effect::Block)),
                Verdict::Refuse(_)
            ));
            assert!(matches!(
                connected(mode, blocked(), all(Effect::Allow)),
                Verdict::Refuse(_)
            ));
        }

        for mode in [ApprovalMode::Ask, ApprovalMode::Auto] {
            assert_eq!(connected(mode, allowed(), all(Effect::Ask)), Verdict::Ask);
        }
        // A name alone allows nothing...
        assert_eq!(
            connected(
                ApprovalMode::Ask,
                search(ToolRule::Default, Review::Seen),
                all(Effect::Allow)
            ),
            Verdict::Ask
        );
    }

    #[test]
    fn a_connected_tool_the_nano_was_not_told_about_never_runs() {
        let news = Connected {
            is_news: true,
            ..search(ToolRule::Allow, Review::Seen)
        };

        for mode in MODES {
            assert_eq!(
                connected(mode, news.clone(), Vec::new()),
                Verdict::Refuse(CHANGED.into())
            );
            assert_eq!(
                standing(mode, false, Vec::new()).decide(SEARCH, &json!({})),
                Verdict::Refuse(GONE.into())
            );
        }
    }
}
