//! Files that connected apps send, in an answer or as a link in one, and where they go on a nano's computer.

use std::time::Duration;

use laravel::ai::{ContentPart, Message, ToolOutput};
use laravel::db;
use laravel::http::client::reqwest::Url;
use serde_json::{Value, json};

use crate::actions::approvals::Gate;
use crate::actions::places;
use crate::models::Nano;
use crate::services::approvals::is_connected;
use crate::services::mcp::schemas::SEPARATOR;
use crate::services::mcp::{SentFile, Unsent};
use crate::services::public_web::{self, Failure, Wanted};
use crate::services::sandbox::{MAX_WRITE_BYTES, Sandbox, UNAVAILABLE};
use crate::services::sent_links::{has_link, mentions};

/// How far back an answer can be. A nano doesn't see more of its chat either.
const MAX_MESSAGES: u64 = 200;

const TIMEOUT: Duration = Duration::from_mins(3);

const NOT_SENT: &str = "No app sent that link in this chat, or a nano had written it there first, so it wasn't used. Copy the whole address from the app's \
    answer, exactly as it is there. If the answer isn't there any more, ask the app again. For any other address, use \
    fetch_page.";

const WEB_PAGE: &str = "This is a web page. If you expected another kind of file, the link may need a sign-in, which \
    Nanocrew never sends along. Then ask the app for the file another way.";

/// Put files from an app on the nano's computer, and say where each is.
pub async fn keep(nano: &Nano, app: &str, files: Vec<SentFile>) -> laravel::Result<Value> {
    let sandbox = laravel::resolve::<Sandbox>().await?;
    // Never the same twice, so nothing that's there already is replaced...
    let folder = format!("apps/{app}/{}", laravel::str::uuid7());
    let mut kept = Vec::new();
    let mut unavailable = None;

    for (SentFile { name, bytes }, number) in files.into_iter().zip(1..) {
        // Two of them can have the same name...
        let path = format!("{folder}/{number}/{name}");
        // Starting a computer can take minutes, so one that doesn't start isn't tried for each file...
        if let Some(problem) = &unavailable {
            kept.push(json!({ "name": name, "problem": problem }));
            continue;
        }

        let saved = match bytes {
            Ok(bytes) => sandbox.write_file(&nano.sandbox, &path, &bytes).await,
            Err(why) => Err(laravel::abort_with(422, why.why())),
        };

        // The call is done, so what came of it must not be lost with a file...
        kept.push(match saved {
            Ok(()) => json!({ "name": name, "path": format!("/workspace/{path}") }),
            Err(error) if error.status().is_client_error() => {
                let is_down = error.status() == UNAVAILABLE;
                let problem = places::told_in_chat(error).to_string();
                unavailable = is_down.then(|| problem.clone());

                json!({ "name": name, "problem": problem })
            }
            Err(error) => {
                laravel::report(error);

                json!({ "name": name, "problem": "It couldn't be saved." })
            }
        });
    }

    Ok(kept.into())
}

/// Download what an app sent a link to, without its sign-in, and put it on the nano's computer. The address has
/// to be one that an answer had, exactly, or a nano without a network could send something out in one.
pub async fn save_linked(nano: &Nano, gate: &Gate, address: &str) -> laravel::Result<Value> {
    let address = address.trim();
    let app = sender_of(nano, gate, address)
        .await?
        .ok_or_else(|| laravel::abort_with(422, NOT_SENT))?;
    let wanted = Wanted {
        accept: "*/*",
        user_agent: None,
        limit: |_| (MAX_WRITE_BYTES, Unsent::TooLarge.why()),
    };
    let download = public_web::download(address, &wanted, |address| gate.refuses_link(address));
    let found = tokio::time::timeout(TIMEOUT, download)
        .await
        .map_err(|_| laravel::abort_with(422, "That link took too long to answer."))?
        .map_err(explain)?;
    let kind = found.media_type.unwrap_or_default();
    let is_page = kind.to_ascii_lowercase().starts_with("text/html");
    let file = SentFile::answered(found.disposition.as_deref(), Some(address), &kind, found.bytes);

    let mut files = keep(nano, &app, vec![file]).await?;

    // Many sites answer with a page to sign in on, and not with an error...
    if is_page && files[0]["path"].is_string() {
        files[0]["note"] = json!(WEB_PAGE);
    }

    Ok(files)
}

fn explain(failure: Failure) -> laravel::Error {
    match failure {
        // Each storage has another status for one that ran out...
        Failure::Status(status @ 400..=499) => laravel::abort_with(
            422,
            format!(
                "That link doesn't work (error {status}). It may have run out, because many only work for a while. Ask \
                 the app for the file again and use the new link right away. If that fails too, it may need a sign-in, \
                 which Nanocrew never sends along with a link."
            ),
        ),
        failure => failure.into(),
    }
}

/// The app whose answer in this chat had this link. Only the answers of whoever the nano works for count, and only
/// if the nano hadn't written the address itself before: many apps repeat what they're sent.
async fn sender_of(nano: &Nano, gate: &Gate, address: &str) -> laravel::Result<Option<String>> {
    let (conversation_id, user_id) = (nano.conversation_id.as_str(), gate.person().id());
    let rows: Vec<(u64, String, bool)> = db::query!(
        "SELECT id, payload, is_theirs FROM (
            SELECT messages.id, messages.payload, COALESCE(runs.user_id = {user_id}, 0) AS is_theirs
            FROM agent_conversation_messages AS messages
            LEFT JOIN runs ON runs.id = json_extract(messages.meta, '$.run_id')
            WHERE messages.conversation_id = {conversation_id} AND messages.role <> 'user'
            ORDER BY messages.id DESC LIMIT {MAX_MESSAGES}
        ) ORDER BY id"
    )
    .select_as()
    .await?;

    for (id, payload, is_theirs) in rows {
        let message: Message = serde_json::from_str(&payload)?;

        // In a step, the calls come before what came of them...
        for part in &message.content {
            match part {
                ContentPart::ToolCall(call)
                    if is_connected(&call.name) && mentions(&call.arguments.to_string(), address) =>
                {
                    return Ok(None);
                }
                ContentPart::ToolResult(result) if is_theirs && !result.failed && !result.denied => {
                    let (Some((app, _)), ToolOutput::Json(output)) =
                        (result.name.split_once(SEPARATOR), &result.output)
                    else {
                        continue;
                    };

                    if output["result"].as_str().is_some_and(|text| has_link(text, address)) {
                        let is_ours = was_written_before(id, address).await?;

                        return Ok((!is_ours).then(|| app.to_owned()));
                    }
                }
                _ => {}
            }
        }
    }

    Ok(None)
}

/// Whether any nano wrote this address into an app before that message, in any chat. Otherwise one could put it
/// there from a group, or leave it for another nano, and then find it as if it were the app's.
async fn was_written_before(message_id: u64, address: &str) -> laravel::Result<bool> {
    let Some(host) = Url::parse(address)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
    else {
        return Ok(true);
    };
    // A step is saved before its tools run, so what was written is there before an answer can repeat it...
    let earlier: Vec<(String,)> = db::query!(
        "SELECT payload FROM agent_conversation_messages
         WHERE id < {message_id} AND role = 'assistant' AND instr(lower(payload), {host}) > 0"
    )
    .select_as()
    .await?;

    for (payload,) in earlier {
        let message: Message = serde_json::from_str(&payload)?;
        let writes = message.content.iter().any(|part| {
            matches!(part, ContentPart::ToolCall(call)
                if is_connected(&call.name) && mentions(&call.arguments.to_string(), address))
        });

        if writes {
            return Ok(true);
        }
    }

    Ok(false)
}
