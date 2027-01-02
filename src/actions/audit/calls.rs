//! What nanos do: every call that changes something or sends something out, and every one that was refused.

use serde_json::Value;

use crate::actions::transcripts;
use crate::models::{About, ApprovalMode, Area, Decision, Did, Effect, Nano, Run, ToolRule};
use crate::services::approvals::{Connected, Declared, Site, Standing, Verdict};

use super::Record;

/// The tools that only look at something, show their person something, or arrange the nano's own work. Every other
/// one is in the log, also one that nobody thought of here.
pub const ONLY_LOOK: [&str; 44] = [
    "recall_memory",
    "search_chat",
    "read_chat",
    "find_tools",
    "list_routines",
    "take_screenshot",
    "record_screen",
    "show_video",
    "use_skill",
    "list_nanos",
    "list_models",
    "list_pages",
    "look_at_page",
    "read_artifact_data",
    "list_lists",
    "read_records",
    "list_tasks",
    "look_at_task",
    "offer_app",
    "show_pull_request",
    "ask_question",
    "start_subagent",
    "message_subagent",
    "look_at_subagents",
    "stop_subagent",
    "finish_goal",
    "wait_for",
    "ask_owner",
    "read_mail",
    "read_transcript",
    "list_code_workplaces",
    "find_repositories",
    "read_result",
    "check_command",
    "check_on_computer",
    "list_files",
    "read_file",
    "search_files",
    "read_page",
    "see_page",
    "scroll_page",
    "use_tab",
    "see_desktop",
    "split_off",
];

/// What each tool in the log did, in words that come after the nano's name. The same goes for the ones above, which
/// are only in there when they were refused.
pub fn words(tool: &str) -> Option<(Area, &'static str)> {
    use Area::{Apps, Coding, Computer, Crew, Knowledge, Making, Money, Talk, Web};

    Some(match tool {
        "run_command" => (Computer, "ran a command"),
        "stop_command" => (Computer, "stopped a command"),
        "check_command" => (Computer, "looked at a command"),
        "write_file" => (Computer, "wrote a file"),
        "edit_file" => (Computer, "changed a file"),
        "read_file" => (Computer, "read a file"),
        "list_files" | "search_files" => (Computer, "looked through its files"),
        "use_desktop" => (Computer, "used its desktop"),
        "see_desktop" => (Computer, "looked at its desktop"),
        "give_files" => (Computer, "gave files to someone"),
        "record_screen" | "show_video" => (Computer, "recorded its screen"),
        "open_page" => (Web, "opened a page in its browser"),
        "fetch_page" => (Web, "read a web page"),
        "click" | "click_at" => (Web, "clicked on a page"),
        "drag_at" => (Web, "dragged something on a page"),
        "type_text" | "press_keys" => (Web, "typed on a page"),
        "choose" => (Web, "chose something on a page"),
        "fill_form" => (Web, "filled in a form"),
        "upload_file" => (Web, "uploaded a file to a page"),
        "read_page" | "see_page" | "scroll_page" | "take_screenshot" => (Web, "looked at a page"),
        "use_tab" => (Web, "used another tab"),
        "request_takeover" => (Web, "asked someone to take over its browser"),
        "web_search" => (Web, "searched the web"),
        "save_picture" => (Web, "saved a picture from the web"),
        "save_linked_file" => (Web, "saved a file from a link"),
        "make_picture" => (Making, "had a picture made"),
        "sign_in" => (Money, "signed in to a site with a saved login"),
        "request_login" => (Money, "asked for a login"),
        "list_logins" => (Money, "looked at which logins there are"),
        "pay" => (Money, "paid with a saved card"),
        "list_payment_cards" => (Money, "looked at which cards there are"),
        "remember" => (Knowledge, "remembered something"),
        "correct_memory" => (Knowledge, "changed a memory"),
        "forget_memory" => (Knowledge, "forgot a memory"),
        "recall_memory" => (Knowledge, "looked through its memory"),
        "report_work" => (Knowledge, "added to someone’s work history"),
        "create_routine" => (Knowledge, "made a routine"),
        "change_routine" => (Knowledge, "changed a routine"),
        "delete_routine" => (Knowledge, "deleted a routine"),
        "list_routines" => (Knowledge, "looked at its routines"),
        "save_skill" => (Knowledge, "wrote a skill"),
        "change_skill" => (Knowledge, "changed a skill"),
        "use_skill" => (Knowledge, "used a skill"),
        "ask_nano" => (Crew, "asked another nano"),
        "tell_nano" => (Crew, "wrote to another nano"),
        "create_nano" => (Crew, "hired a nano"),
        "change_nano" => (Crew, "changed a nano"),
        "set_nano_aside" => (Crew, "archived a nano"),
        "bring_back_nano" => (Crew, "restored a nano"),
        "stop_nano" => (Crew, "stopped a nano"),
        "list_nanos" | "list_models" => (Crew, "looked at which nanos or models there are"),
        "make_group" => (Crew, "made a group"),
        "change_group" => (Crew, "changed a group"),
        "post_to_group" => (Crew, "wrote to a group"),
        "start_subagent" | "message_subagent" | "look_at_subagents" | "stop_subagent" | "split_off" => {
            (Crew, "used a subagent")
        }
        "join_meeting" => (Talk, "joined a meeting"),
        "leave_meeting" => (Talk, "left a meeting"),
        "read_transcript" => (Talk, "read what was said in a meeting"),
        "place_call" => (Talk, "made a call"),
        "read_mail" => (Talk, "read its mail"),
        "answer_mail" => (Talk, "answered a mail"),
        "search_chat" | "read_chat" | "read_result" => (Talk, "looked through its chats"),
        "ask_question" | "ask_owner" => (Talk, "asked its person something"),
        "finish_goal" | "wait_for" => (Talk, "arranged its own work"),
        "start_coding" => (Coding, "started a coding agent"),
        "continue_coding" => (Coding, "sent a coding agent on"),
        "stop_coding" => (Coding, "stopped a coding agent"),
        "add_code_workplace" => (Coding, "added a code workplace"),
        "change_code_workplace" => (Coding, "changed a code workplace"),
        "delete_code_workplace" => (Coding, "deleted a code workplace"),
        "list_code_workplaces" | "find_repositories" => (Coding, "looked at where it can code"),
        "show_pull_request" => (Coding, "showed a pull request"),
        "run_on_computer" => (Coding, "ran a command on someone’s own computer"),
        "stop_on_computer" => (Coding, "stopped a command on someone’s own computer"),
        "check_on_computer" => (Coding, "looked at a command on someone’s own computer"),
        "make_page" | "make_artifact" => (Making, "made an artifact"),
        "change_page" | "change_artifact" => (Making, "changed an artifact"),
        "answer_comment" => (Making, "answered a comment on an artifact"),
        "save_artifact_data" => (Making, "saved data in an artifact"),
        "list_pages" | "look_at_page" | "read_artifact_data" => (Making, "looked at an artifact"),
        "make_list" => (Making, "made a list"),
        "change_list" => (Making, "changed a list"),
        "save_records" => (Making, "saved records in a list"),
        "delete_records" => (Making, "deleted records from a list"),
        "list_lists" | "read_records" => (Making, "looked at a list"),
        "add_task" => (Making, "added a task"),
        "change_task" => (Making, "changed a task"),
        "comment_on_task" => (Making, "commented on a task"),
        "list_tasks" | "look_at_task" => (Making, "looked at a task"),
        "offer_app" | "find_tools" => (Apps, "looked for an app"),
        _ => return None,
    })
}

/// The same for a call that came to nothing: "ran a command" becomes "run a command", to go after "wanted to".
pub fn wanted(words: &str) -> String {
    let (did, rest) = words.split_once(' ').unwrap_or((words, ""));
    let would = match did {
        "added" => "add",
        "answered" => "answer",
        "archived" => "archive",
        "arranged" => "arrange",
        "asked" => "ask",
        "changed" => "change",
        "chose" => "choose",
        "clicked" => "click",
        "commented" => "comment",
        "deleted" => "delete",
        "dragged" => "drag",
        "filled" => "fill",
        "forgot" => "forget",
        "gave" => "give",
        "had" => "have",
        "hired" => "hire",
        "joined" => "join",
        "left" => "leave",
        "looked" => "look",
        "made" => "make",
        "opened" => "open",
        "paid" => "pay",
        "ran" => "run",
        "read" => "read",
        "recorded" => "record",
        "remembered" => "remember",
        "restored" => "restore",
        "saved" => "save",
        "searched" => "search",
        "sent" => "send",
        "showed" => "show",
        "signed" => "sign",
        "started" => "start",
        "stopped" => "stop",
        "typed" => "type",
        "uploaded" => "upload",
        "used" => "use",
        "wrote" => "write",
        other => other,
    };

    format!("{would} {rest}")
}

/// For a tool of a server that someone connected, and for one that there isn't.
pub const fn other_words(about: Option<About>) -> &'static str {
    match about {
        Some(About::Connection) => "used a connected app",
        _ => "used something it doesn’t have",
    }
}

/// A call that's about to run, or that won't.
pub struct Call<'a> {
    pub tool: &'a str,
    pub arguments: &'a Value,
    /// Whether it's a subagent's, whose work is only for its person.
    pub apart: bool,
}

/// Write down what came of a call. One that only looks at something is in there only when it was refused.
pub async fn log(
    nano: &Nano,
    run_id: Option<u64>,
    person: crate::models::Person,
    standing: &Standing,
    call: &Call<'_>,
    decision: Decision,
) -> laravel::Result<()> {
    let Call { tool, arguments, apart } = *call;

    if decision.let_through() && ONLY_LOOK.contains(&tool) {
        return Ok(());
    }

    let run = match run_id {
        Some(id) => Run::find(id).await?,
        None => None,
    };
    let is_private = apart
        || !transcripts::is_public(tool, true, !decision.let_through())
        || run
            .as_ref()
            .is_some_and(|run| run.trigger.is_private() || run.guest_id.is_some());
    let connected = standing.connected.get(tool);
    let (area, _) = words(tool).unwrap_or((Area::Apps, ""));

    Record {
        area,
        guest_id: run.as_ref().and_then(|run| run.guest_id),
        run_id,
        // A model can make up a name, and then it's its own words...
        tool: match connected {
            Some(connected) => plain_name(&connected.tool),
            None => words(tool).map(|_| tool.to_owned()),
        },
        decision: Some(decision),
        about: match connected {
            Some(connected) => Some((About::Connection, connected.server_id)),
            None => thing(tool, arguments),
        },
        site: Declared::of(tool).site(arguments).and_then(|site| plain_site(&site)),
        is_private,
        ..super::by(person, Did::UsedTool).on(nano)
    }
    .save()
    .await
}

/// Who let a call through that the rules allow, or that got a yes of its own.
pub fn allowed_by(standing: &Standing, tool: &str, arguments: &Value) -> Decision {
    let allows = |standing: &Standing| standing.decide(tool, arguments) == Verdict::Allow;
    let asking = Standing {
        mode: match standing.mode {
            ApprovalMode::Never => ApprovalMode::Ask,
            mode => mode,
        },
        ..standing.clone()
    };
    let unruled = Standing {
        yes_to_lists: Vec::new(),
        rules: standing
            .rules
            .iter()
            .filter(|rule| rule.effect != Effect::Allow)
            .cloned()
            .collect(),
        connected: with_rule(standing, ToolRule::Allow),
        logins: standing
            .logins
            .iter()
            .map(|(id, login)| {
                let mut login = login.clone();
                login.asks = true;

                (*id, login)
            })
            .collect(),
        workplaces: standing.workplaces.keys().map(|name| (name.clone(), true)).collect(),
        computers: standing.computers.keys().map(|name| (name.clone(), true)).collect(),
        ..asking.clone()
    };

    if allows(&unruled) {
        return Decision::Free;
    }

    if !allows(&asking) {
        return Decision::NeverAsk;
    }

    // They said yes to one like it for the rest of this request...
    let without_yes = Standing {
        yes_to_lists: Vec::new(),
        ..asking
    };

    if allows(&without_yes) {
        Decision::Rule
    } else {
        Decision::Person
    }
}

/// Whether a call that's refused is refused because its person blocked it.
pub fn refused_by(standing: &Standing, tool: &str, arguments: &Value) -> Decision {
    let unblocked = Standing {
        rules: standing
            .rules
            .iter()
            .filter(|rule| rule.effect != Effect::Block)
            .cloned()
            .collect(),
        connected: with_rule(standing, ToolRule::Block),
        ..standing.clone()
    };

    match unblocked.decide(tool, arguments) {
        Verdict::Refuse(_) => Decision::Refused,
        _ => Decision::RuleRefused,
    }
}

/// The connected tools as they'd be if nobody had said `gone` about any.
fn with_rule(standing: &Standing, gone: ToolRule) -> std::collections::HashMap<String, Connected> {
    standing
        .connected
        .iter()
        .map(|(name, tool)| {
            let mut tool = tool.clone();

            if tool.rule == gone {
                tool.rule = ToolRule::Default;
            }

            (name.clone(), tool)
        })
        .collect()
}

/// What a call is about, by the number it gives. Nanos can give any, so what it's called is only shown if it's there.
fn thing(tool: &str, arguments: &Value) -> Option<(About, u64)> {
    let (about, argument) = match tool {
        "change_page" | "change_artifact" | "save_artifact_data" => (About::Page, "id"),
        "answer_comment" => (About::Page, "artifact"),
        "change_list" => (About::List, "id"),
        "save_records" | "delete_records" => (About::List, "list"),
        "change_task" | "comment_on_task" => (About::Task, "task"),
        "change_routine" | "delete_routine" => (About::Routine, "id"),
        "ask_nano" | "tell_nano" | "change_nano" | "set_nano_aside" | "bring_back_nano" | "stop_nano" => {
            (About::Nano, "id")
        }
        "change_group" | "post_to_group" => (About::Group, "id"),
        "sign_in" => (About::SavedLogin, "login"),
        "pay" => (About::PaymentCard, "card"),
        _ => return None,
    };
    // More than the column holds is a number of nothing...
    let id = arguments[argument].as_u64().filter(|id| i64::try_from(*id).is_ok())?;

    Some((about, id))
}

/// A server names its own tools, so only a name that looks like one is kept.
fn plain_name(name: &str) -> Option<String> {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "_-./".contains(c);

    (!name.is_empty() && name.len() <= 64 && name.chars().all(is_plain)).then(|| name.to_owned())
}

/// A site's name, without any part that could be a key. Some services put one in front of theirs, and then only
/// theirs is left.
pub fn plain_site(site: &Site) -> Option<String> {
    let host = site.host();
    let labels: Vec<&str> = host.split('.').collect();
    let is_long = |label: &&str| label.len() >= 12;
    let could_be_key =
        |label: &&str| label.len() > 30 || is_long(label) && label.contains(|c: char| c.is_ascii_digit());

    // Theirs is the last two, or three where the one before the last is as short as in `co.uk`...
    let theirs = match labels.as_slice() {
        [.., short, _] if short.len() <= 3 => 3,
        _ => 2,
    };
    let (front, theirs) = labels.split_at(labels.len().saturating_sub(theirs));
    let kept = if front.iter().any(is_long) { theirs } else { &labels };

    (host.len() <= 100 && !kept.iter().any(could_be_key)).then(|| kept.join("."))
}
