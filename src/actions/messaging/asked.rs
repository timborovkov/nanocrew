use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::approval_address;
use super::emails::{Does, Email};
use crate::actions::approvals::{self, Question};
use crate::actions::delegation::Errand;
use crate::actions::waiting::Step;
use crate::actions::{groups, list_changes};
use crate::models::{AskedMail, Group, Nano, NanoChange, PartName, Review, Run};
use crate::services::approvals::Declared;
use crate::services::hidden::reveal;

/// A piece of what a run asks, for a channel to draw its own way. Hidden characters are spelled out.
pub enum Part {
    Bold(String),
    Text(String),
    /// Something exactly as it is, such as a call's inputs. Nothing in it may look like the text around it.
    Block(String),
}

/// What a run waits for its owner to say yes to.
pub async fn questions(run: &Run, nano: &Nano) -> laravel::Result<Vec<Question>> {
    let Some(nano) = groups::present(nano, run.conversation()).await? else {
        return Ok(Vec::new());
    };
    let step = match run.waits_in {
        Some(message_id) => Step::load(&nano, message_id).await?,
        None => None,
    };

    approvals::questions(&nano, run, step.map(|step| step.pending()).unwrap_or_default()).await
}

/// What stands above a question.
pub fn title(nano: &Nano) -> Part {
    Part::Bold(format!("{} needs your answer", reveal(&nano.name)))
}

/// Whether nothing it asks about can run any more.
pub fn is_lost(asked: &[Question]) -> bool {
    asked.iter().all(|question| question.outdated)
}

/// Whether all it waits for is that its owner uses its browser, as in `resources/js/lib/screen.ts`.
pub fn wants_takeover(asked: &[Question]) -> bool {
    !asked.is_empty() && asked.iter().all(is_takeover)
}

pub fn is_takeover(question: &Question) -> bool {
    question.tool == "request_takeover"
}

/// Whether its owner has to enter a login. That's only possible in the app, and never in a chat.
pub fn wants_login(question: &Question) -> bool {
    question.tool == "request_login"
}

/// Whether it wants to pay. Only the app's own card can say yes to that, with all there is to see on it.
pub fn wants_to_pay(question: &Question) -> bool {
    Declared::pays(&question.tool)
}

/// Whether a server wants to know something first. Only the app's own card has what they can answer.
pub fn wants_answers(question: &Question) -> bool {
    question.inquiry.is_some()
}

/// Who a run works for and in which group, when that isn't plainly its owner in the nano's own chat.
/// The card in the app says the same.
async fn reason(run: &Run) -> laravel::Result<Option<String>> {
    if let Some(Errand { from, through, group }) = Errand::of(run).await? {
        let through = through
            .map(|name| format!(", through {}", reveal(&name)))
            .unwrap_or_default();
        let place = group
            .map(|group| format!(", in {}", reveal(&group)))
            .unwrap_or_default();

        return Ok(Some(format!("It needs this for {}{through}{place}.", reveal(&from))));
    }

    let group = match run.group_id {
        Some(id) => Group::find(id).await?,
        None => None,
    };

    Ok(group.map(|group| format!("It asks this in {}.", reveal(&group.name))))
}

/// Everything a run asks, in words. Whoever answers has to see all of it, so a channel that can't show it
/// whole sends them to the app instead.
pub async fn describe(run: &Run, nano: &Nano, asked: &[Question]) -> laravel::Result<Vec<Part>> {
    let mut parts = vec![title(nano)];

    if let Some(reason) = reason(run).await? {
        parts.push(words(format!("\n{reason}")));
    }

    for question in asked {
        parts.push(words("\n\n"));
        parts.push(words(name(question)));
        parts.push(words(who_else(question)));

        if let Some(artifact) = &question.artifact {
            parts.push(words(format!(" “{}”", reveal(artifact))));
        }

        if let Some(login) = &question.login {
            let username = match login.username.as_str() {
                "" => String::new(),
                username => format!(", as {username}"),
            };
            parts.push(words("\n"));
            parts.push(Part::Block(reveal(&format!("{}{username}", login.site))));
        }

        if let Some(payment) = &question.payment {
            parts.push(words("\n"));
            parts.push(Part::Block(reveal(&payment.site)));
            parts.push(words("\nThe app shows what it wants to pay, and what the page says."));
        }

        if let Some(place) = &question.workplace {
            let session = place.session.iter().map(|name| format!(": {name}")).collect::<String>();
            let branch = place
                .branch
                .as_ref()
                .map(|branch| format!(", from {branch}"))
                .unwrap_or_default();
            parts.push(words("\n"));
            parts.push(Part::Block(reveal(&format!(
                "{}, in {}{session}{branch}",
                place.agent.name(),
                place.repository
            ))));
        }

        if let Some(computer) = &question.computer {
            parts.push(words("\n"));
            parts.push(Part::Block(reveal(&format!(
                "{}, as {}",
                computer.name, computer.runs_as
            ))));
        }

        if let Some(entry) = &question.entry {
            let place = if entry.shared { "Shared memory" } else { "Its memory" };
            parts.push(words(format!("\n{place} says now:\n")));
            parts.push(Part::Block(reveal(&entry.text)));
        }

        if let Some(skill) = &question.skill {
            let now = json!({ "description": skill.description, "steps": skill.steps });
            parts.push(words("\nThe skill says now:\n"));
            parts.push(Part::Block(readable(&now)));
            parts.push(words("\nIt would change to:"));
        }

        if let Some(change) = &question.nano {
            parts.extend(changed_parts(change));
        }

        let (change, more) = match &question.list {
            Some(change) if question.tool == "delete_records" => list_changes::first_few(change),
            Some(change) => (change.what.clone(), None),
            None => (String::new(), None),
        };
        let email = email(question);
        let inputs = [
            question.request.clone().unwrap_or_default(),
            // Those parts say it all...
            if question.nano.is_some() {
                String::new()
            } else if let Some(email) = &email {
                head(email)
            } else if let Some(mail) = &question.mail {
                reveal(&mail_lines(mail))
            } else if wants_login(question) || wants_to_pay(question) {
                String::new()
            } else if change.is_empty() {
                readable(&question.arguments)
            } else {
                reveal(&change)
            },
        ];
        let inputs = inputs.join("\n").trim_start().to_owned();

        if !inputs.is_empty() {
            parts.push(words("\n"));
            parts.push(Part::Block(inputs));
        }

        if let Some(email) = email.filter(|email| !email.text.is_empty()) {
            parts.push(words("\n"));
            parts.push(Part::Block(reveal(&email.text)));
        }

        if let Some(text) = question.mail.as_ref().and(question.arguments["text"].as_str()) {
            parts.push(words("\n"));
            parts.push(Part::Block(reveal(text)));
        }

        for form in question.inquiry.iter().flatten() {
            let server = question
                .connected
                .as_ref()
                .map_or("The server", |tool| tool.server.as_str());
            parts.push(words(format!("\n{} asks first:\n", reveal(server))));
            parts.push(Part::Block(reveal(&form.message)));
        }

        if let Some(more) = more {
            parts.push(words(format!(
                "\n{more} The app shows them all: {}",
                approval_address(run)
            )));
        }

        if question.outdated {
            parts.push(words("\nThis tool changed or went away, so it won’t be used."));
        } else if question
            .connected
            .as_ref()
            .is_some_and(|tool| tool.review != Review::Seen)
        {
            parts.push(words(
                "\nThis tool is new or changed, and you haven’t looked at it yet.",
            ));
        }

        if let Some(reason) = &question.reason {
            parts.push(words(format!("\n{}", reveal(reason))));
        }
    }

    if approvals::covers_request(asked) {
        for covers in covers(asked) {
            parts.push(words(format!("\n\n{}", reveal(covers))));
        }
    }

    let held = run
        .review
        .as_ref()
        .map_or(0, |reviewed| reviewed.len().saturating_sub(asked.len()));

    if held > 0 {
        parts.push(words(format!(
            "\n\n{held} more in the same step also wait for your answer."
        )));
    }

    Ok(parts)
}

fn email(question: &Question) -> Option<Email> {
    question
        .connected
        .as_ref()
        .and_then(|_| Email::of(&question.tool, &question.arguments))
}

/// Everything about a mail from a nano's own address but its text, which gets a block of its own.
fn mail_lines(mail: &AskedMail) -> String {
    let mut lines = vec![format!("To: {}", mail.to.join(", "))];

    if !mail.cc.is_empty() {
        lines.push(format!("Cc: {}", mail.cc.join(", ")));
    }

    lines.push(format!("Subject: {}", mail.subject));
    lines.extend(
        mail.files
            .iter()
            .map(|file| format!("File: {} ({} bytes), from {}", file.name, file.size, file.path)),
    );

    lines.join("\n")
}

/// Everything about an email but its text, which gets a block of its own, so that nothing in it can pass for
/// one of these.
fn head(email: &Email) -> String {
    let lines = email
        .lines
        .iter()
        .map(|(name, value)| format!("{name}: {}", reveal(value)));
    let rest = readable(&Value::Object(email.rest.clone()));

    lines
        .chain((!rest.is_empty()).then_some(rest))
        .collect::<Vec<_>>()
        .join("\n")
}

fn words(text: impl Into<String>) -> Part {
    Part::Text(text.into())
}

/// What else a yes covers, once each.
fn covers(asked: &[Question]) -> BTreeSet<&str> {
    let changes = asked.iter().filter_map(|question| question.list.as_ref());

    changes.filter_map(|change| change.covers.as_deref()).collect()
}

/// What a call does, in a few words. The exact inputs are always beside it.
pub fn name(question: &Question) -> String {
    if let Some(tool) = &question.connected {
        // One they haven't looked at may only look like it. The exact name is always there, because an owner
        // may know the tool by it...
        if let Some(email) = email(question).filter(|_| tool.review == Review::Seen) {
            let what = match email.does {
                Does::Send => "Send an email",
                Does::Draft => "Save a draft of an email",
            };

            return format!("{what} with {} ({})", reveal(&tool.server), reveal(&question.tool));
        }

        return format!("Use {} ({})", reveal(&tool.server), reveal(&question.tool));
    }

    if let Some(change) = &question.list {
        return reveal(&change.title);
    }

    match question.tool.as_str() {
        "run_command" => "Run a command",
        "write_file" => "Write a file",
        "edit_file" => "Edit a file",
        "search_files" => "Search files",
        "web_search" => "Search the web",
        "make_picture" => "Make a picture, which can cost money",
        "open_page" => "Open a web page",
        "fetch_page" => "Read a web page",
        "save_linked_file" => "Save a file that an app sent as a link",
        "click" => "Click on a web page",
        "type_text" => "Type on a web page",
        "click_at" => "Click at a point on a web page",
        "drag_at" => "Drag something on a web page",
        "choose" => "Choose from a list on a web page",
        "fill_form" => "Fill in a form on a web page",
        "upload_file" => "Upload files to a web page",
        "list_logins" => "Look at your saved logins",
        "sign_in" => "Sign in with a login you saved",
        "start_coding" => "Have a coding agent do this",
        "continue_coding" => "Have a coding agent go on",
        "stop_coding" => "Stop a coding agent",
        "run_on_computer" => "Run a command on your computer",
        "check_on_computer" => "Look at a command on your computer",
        "stop_on_computer" => "End a command on your computer",
        "list_code_workplaces" => "Look at your code workplaces",
        "find_repositories" => "Look up your repositories on GitHub",
        // What it's like if the inputs say nothing else...
        "add_code_workplace" => {
            "Add a code workplace, for all your nanos and asking you before each task unless it says otherwise"
        }
        "change_code_workplace" => "Change a code workplace",
        "delete_code_workplace" => "Delete a code workplace",
        "list_payment_cards" => "Look at your payment cards",
        "pay" => "Pay with a card you keep here",
        "request_login" => "Wants a login from you, for its browser",
        "press_keys" => "Type or press keys on a web page",
        "use_desktop" => "Use its desktop",
        "request_takeover" => "Needs you in its browser",
        "remember" => "Save to memory",
        "correct_memory" => "Correct memory",
        "forget_memory" => "Delete from memory",
        "create_routine" => "Set up a routine",
        "change_routine" => "Change a routine",
        "delete_routine" => "Delete a routine",
        "make_page" => "Make a page",
        "change_page" => "Change the page",
        "make_artifact" => "Make an artifact",
        "change_artifact" => "Change the artifact",
        "read_artifact_data" => "Read what an artifact remembers",
        "answer_comment" => "Answer a comment on the artifact",
        "save_artifact_data" => "Change what the artifact remembers",
        "make_list" => "Make a list",
        "change_list" => "Change a list",
        "save_records" => "Save to a list",
        "delete_records" => "Delete from a list",
        "add_task" => "Add a task to the board",
        "change_task" => "Change a task",
        "comment_on_task" => "Comment on a task",
        "ask_nano" => "Ask another nano",
        "tell_nano" => "Tell another nano something",
        "list_nanos" => "Look at the other nanos",
        "list_models" => "See which models you have",
        "create_nano" => return about_nano("Make a nano called", question),
        "change_nano" => return about_nano("Change", question),
        "set_nano_aside" => return about_nano("Set aside", question),
        "bring_back_nano" => return about_nano("Bring back", question),
        "stop_nano" => return about_nano("Stop", question),
        "make_group" => "Make a group",
        "change_group" => "Change a group",
        "post_to_group" => "Write to a group",
        "read_transcript" => "Read what was said in a meeting or on a call",
        "read_mail" => "Read mail from others",
        "answer_mail" => "Answer a mail",
        "write_mail" => "Write a mail to someone",
        "place_call" => "Call someone on the phone",
        "give_files" => "Give you or others files",
        "offer_app" => "Offer to connect an app",
        "show_pull_request" => "Show a pull request",
        "ask_question" => "Ask you something",
        "report_work" => "Report what it worked on",
        "use_skill" => "Load a skill",
        "save_skill" if question.arguments["shared"] == true => "Save a skill for all your nanos",
        "save_skill" => "Save a skill for itself",
        "change_skill" => "Change a skill",
        other => return format!("Use {}", reveal(other)),
    }
    .to_owned()
}

fn about_nano(what: &str, question: &Question) -> String {
    match &question.nano {
        Some(change) => format!("{what} “{}”", reveal(&change.name)),
        None => format!("{what} a nano"),
    }
}

/// Each part of a nano that would change, whole, with what it says now.
fn changed_parts(change: &NanoChange) -> Vec<Part> {
    let mut parts = Vec::new();

    for part in &change.parts {
        let name = match part.what {
            PartName::Name => "Name",
            PartName::Role => "Role",
            PartName::Instructions => "Instructions",
            PartName::Introduction => "Introduction",
            PartName::Color => "Colour",
            PartName::Picture => "Picture",
            PartName::Model => "Model",
            PartName::Effort => "Thinking effort",
        };

        if let Some(before) = part.before.as_ref().filter(|before| !before.is_empty()) {
            parts.push(words(format!("\n{name} now:\n")));
            parts.push(Part::Block(reveal(before)));
            parts.push(words("\nIt would change to:\n"));
        } else {
            parts.push(words(format!("\n{name}:\n")));
        }

        parts.push(Part::Block(reveal(&part.after)));
    }

    parts
}

/// Who else gets a change to a skill, as `whoElse` in `resources/js/lib/skills.ts` says it.
fn who_else(question: &Question) -> String {
    match &question.skill {
        Some(skill) if skill.shared => " for all your nanos".to_owned(),
        Some(skill) if !skill.also.is_empty() => {
            let others: Vec<_> = skill.also.iter().map(|name| reveal(name)).collect();

            format!(", also used by {}", others.join(", "))
        }
        _ => String::new(),
    }
}

/// Every input as `name: value`, as `readable` in `resources/js/lib/tools.ts` writes them.
fn readable(inputs: &Value) -> String {
    let Some(inputs) = inputs.as_object() else {
        return if inputs.is_null() {
            String::new()
        } else {
            reveal(&inputs.to_string())
        };
    };
    let lines = inputs.iter().map(|(name, value)| {
        let value = match value {
            Value::String(text) => text.clone(),
            other => serde_json::to_string_pretty(other).unwrap_or_default(),
        };
        let (name, value) = (reveal(name), reveal(&value));

        // Indented, so a value can't pass for another input...
        if value.contains('\n') {
            format!("{name}:\n    {}", value.replace('\n', "\n    "))
        } else {
            format!("{name}: {value}")
        }
    });

    lines.collect::<Vec<_>>().join("\n")
}
