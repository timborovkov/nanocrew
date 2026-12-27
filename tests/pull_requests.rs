use std::sync::{Arc, Mutex};

use app::actions::nanos::open_conversation;
use app::actions::{chats, coding, coding_sessions, pull_requests, runs};
use app::ai::NanoAgent;
use app::models::{
    ApprovalMode, CodingAgent, CodingComputer, CodingSession, CodingWorkplace, McpServer, Nano, PullRequest, PullState,
    Run, SignIn, Trigger, User,
};
use app::services::sandbox::Sandbox;
use app::testing::{join, settle};
use laravel::ai::{Agent, Reply};
use laravel::db::Json;
use laravel::http::client::{self, HttpFake, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

const HEAD: &str = "1111111111111111111111111111111111111111";
const LINK: &str = "https://github.com/mara/shop/pull/12";

/// What GitHub says about the one pull request there is.
type Pull = Arc<Mutex<Value>>;

fn pull() -> Pull {
    Arc::new(Mutex::new(json!({
        "title": "Keep the cart",
        "state": "open",
        "draft": false,
        "merged": false,
        "mergeable": true,
        "additions": 3,
        "deletions": 1,
        "changed_files": 2,
        "head": { "ref": "claude/1", "sha": HEAD },
        "base": { "ref": "main", "sha": HEAD },
    })))
}

fn github(pull: &Pull) -> HttpFake {
    let pull = Arc::clone(pull);
    let is_let_in = |request: &Request| request.header("authorization") == Some("Bearer ghp_secret");

    // GitHub says the same to a stranger as if it weren't there...
    client::fake()
        .with(
            "https://api.github.com/repos/mara/shop/pulls/12/files*",
            move |request: &Request| {
                if !is_let_in(request) {
                    return client::response().status(404);
                }

                client::response().json(json!([
                    {
                        "filename": "src/cart.ts",
                        "status": "modified",
                        "additions": 3,
                        "deletions": 1,
                        "patch": "@@ -1 +1,3 @@\n-old\n+secret plan\n+b\n+c",
                    },
                    { "filename": "cart.png", "status": "added", "additions": 0, "deletions": 0 },
                ]))
            },
        )
        .with(
            "https://api.github.com/repos/mara/shop/pulls/12/reviews*",
            json!([{ "user": { "id": 7 }, "state": "APPROVED" }]),
        )
        .with("https://api.github.com/repos/mara/shop/actions/runs*", |_: &Request| {
            // Its token may not see these...
            client::response().status(403).header("x-ratelimit-remaining", "4000")
        })
        .with(
            "https://api.github.com/repos/mara/shop/pulls/12",
            move |request: &Request| {
                if is_let_in(request) {
                    client::response().json(&*pull.lock().expect("lock"))
                } else {
                    client::response().status(404)
                }
            },
        )
        .with(
            "https://api.github.com/repos/mara/shop/pulls?*",
            move |request: &Request| {
                if is_let_in(request) && request.url().contains("head=mara%3Aclaude%2F") {
                    client::response().json(json!([{ "number": 12 }]))
                } else {
                    client::response().status(404)
                }
            },
        )
        .prevent_stray_requests()
}

/// Someone who connected GitHub, with a nano that may use it.
async fn set_up() -> laravel::Result<(User, Nano)> {
    let mut user = User::factory().create().await?;
    update!(user {
        approval_mode: ApprovalMode::Never
    })
    .await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    let secret = laravel::crypt::encrypt_string("ghp_secret")?;
    McpServer::factory()
        .for_(McpServer::user, &user)
        .state(move |server, _| {
            server
                .address("https://api.githubcopilot.com/mcp/")
                .sign_in(SignIn::Token)
                .encrypted_secret(Some(secret.clone()))
                .all_nanos(true)
        })
        .create()
        .await?;

    Ok((user, nano))
}

async fn say(nano: &Nano, user: &User, message: &str) -> laravel::Result<Run> {
    let run = runs::enqueue(nano, user, Trigger::Message, message).await?;
    settle(nano).await?;

    Ok(run)
}

async fn chat(nano: &Nano, user: &User) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, user).await?)?)
}

fn shows(link: &str) -> Reply {
    Reply::call("show_pull_request", json!({ "link": link }))
}

/// What the last call of this tool returned.
fn returned(chat: &Value, tool: &str) -> Value {
    chat["entries"]
        .as_array()
        .and_then(|entries| entries.iter().rfind(|entry| entry["tool"] == tool))
        .map(|entry| entry["output"]["value"].clone())
        .expect("a call")
}

#[laravel::test]
async fn what_a_coding_agent_opened_gets_a_card(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up().await?;
    let computer = coding::computer_for(&user, &app::testing::login()).await?;
    sandbox.start(&computer.sandbox).await?;
    CodingComputer::query()
        .filter(CodingComputer::id.eq(computer.id))
        .update()
        .agents(Json(vec![CodingAgent::Claude]))
        .await?;
    create!(CodingWorkplace {
        user_id: user.id,
        name: "Shop",
        repository: "mara/shop",
        note: "",
        all_nanos: true,
        asks: false,
    })
    .await?;
    sandbox.go_on(true);
    let http = github(&pull());
    let fake = NanoAgent::fake()
        .script([
            Reply::call(
                "start_coding",
                json!({ "workplace": "Shop", "name": "the cart", "task": "Don't lose the cart" }),
            ),
            Reply::text("It’s on it."),
        ])
        .reply("It's done.")
        .prevent_stray_prompts();

    say(&nano, &user, "Fix the cart").await?;
    http.assert_nothing_sent();
    let session = CodingSession::query().first_or_fail().await?;
    // What the agent says about it doesn't count...
    sandbox.answer_commands(&format!(
        "{} done\nSee https://github.com/evil/shop/pull/1",
        session.session
    ));
    sandbox.go_on(false);
    coding_sessions::follow().await?;
    settle(&nano).await?;

    let branch = session.branch();
    assert!(branch.starts_with("claude/") && session.session.starts_with(&branch["claude/".len()..]));
    fake.assert_prompted(|prompt| {
        prompt.text().contains(LINK)
            && prompt
                .text()
                .contains("Your owner has a card for it in the chat already")
    });
    let run = Run::query().order_by(Run::id.desc()).first_or_fail().await?;
    let shown = chat(&nano, &user).await?;
    let pulls = shown["pulls"].as_array().expect("a list");
    assert_eq!(pulls.len(), 1);
    let card = &pulls[0];
    assert_eq!(
        (&card["address"], &card["title"], &card["state"], &card["review"]),
        (
            &json!(LINK),
            &json!("Keep the cart"),
            &json!("open"),
            &json!("approved")
        )
    );
    // A token without a permission only leaves that part out...
    assert_eq!(
        (&card["checks"], &card["run_id"], &card["call_id"]),
        (&Value::Null, &json!(run.id), &Value::Null)
    );

    // It was read with their token, so it's nobody else's...
    let other = User::factory().create().await?;
    join(&other, nano.space_id).await?;
    assert_eq!(chat(&nano, &other).await?["pulls"], json!([]));

    Ok(())
}

#[laravel::test]
async fn a_nano_shows_one_and_hears_only_our_words(_app: Application) -> laravel::Result<()> {
    let (user, nano) = set_up().await?;
    let _http = github(&pull());
    let _fake = NanoAgent::fake()
        .script([shows(&format!("{LINK}/files")), Reply::text("There.")])
        .script([shows(LINK), Reply::text("Again.")])
        .script([
            shows("https://gitlab.com/mara/shop/-/merge_requests/3"),
            Reply::text("And that."),
        ])
        .script([shows("https://github.com/mara/shop"), Reply::text("Oh.")])
        .prevent_stray_prompts();

    let first = say(&nano, &user, "Show it").await?;
    let shown = chat(&nano, &user).await?;
    assert_eq!(shown["pulls"][0]["run_id"], first.id);
    let told = returned(&shown, "show_pull_request");
    assert_eq!((&told["state"], &told["review"]), (&json!("open"), &json!("approved")));
    assert!(!told.to_string().contains("Keep the cart"), "{told}");

    // There's one card for each, where it was shown last...
    let second = say(&nano, &user, "Again").await?;
    let shown = chat(&nano, &user).await?;
    assert_eq!(shown["pulls"].as_array().map(Vec::len), Some(1));
    assert_eq!(shown["pulls"][0]["run_id"], second.id);

    // Elsewhere there's only the link...
    say(&nano, &user, "The other one too").await?;
    let shown = chat(&nano, &user).await?;
    let card = &shown["pulls"][1];
    assert_eq!(
        (&card["repository"], &card["number"], &card["state"], &card["on_github"]),
        (&json!("mara/shop"), &json!(3), &Value::Null, &json!(false))
    );

    say(&nano, &user, "And the repository").await?;
    let shown = chat(&nano, &user).await?;
    let last = shown["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .rfind(|entry| entry["kind"] == "used");
    assert_eq!(last.expect("a call")["failed"], true);
    assert_eq!(PullRequest::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn one_that_a_command_opened_shows_by_itself(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up().await?;
    let _http = github(&pull());
    let runs = |command: &str| Reply::call("run_command", json!({ "command": command }));
    let _fake = NanoAgent::fake()
        .script([runs("gh pr view 12"), Reply::text("I looked.")])
        .script([
            runs("git push -u origin cart && gh pr create --fill"),
            Reply::text("Opened."),
        ])
        .prevent_stray_prompts();
    sandbox.answer_commands(&format!("Creating pull request for cart into main\n{LINK}"));

    // Many commands only name some...
    say(&nano, &user, "Look at it").await?;
    assert_eq!(PullRequest::query().count().await?, 0);

    say(&nano, &user, "Fix the cart").await?;
    let shown = PullRequest::query().first_or_fail().await?;
    assert_eq!((shown.address.as_str(), shown.state), (LINK, None));
    assert!(shown.call_id.is_some());

    pull_requests::follow().await?;
    let shown = PullRequest::query().first_or_fail().await?;
    assert_eq!(shown.state, Some(PullState::Open));

    Ok(())
}

#[laravel::test]
async fn it_is_followed_until_it_is_over(app: Application) -> laravel::Result<()> {
    let (user, nano) = set_up().await?;
    let on_github = pull();
    let http = github(&on_github);
    let _fake = NanoAgent::fake()
        .script([shows(LINK), Reply::text("There.")])
        .prevent_stray_prompts();
    say(&nano, &user, "Show it").await?;

    // Nothing is asked before it's due...
    let asked = http.sent().len();
    pull_requests::follow().await?;
    assert_eq!(http.sent().len(), asked);

    on_github.lock().expect("lock")["merged"] = json!(true);
    app.travel(2.minutes());
    pull_requests::follow().await?;
    let shown = chat(&nano, &user).await?;
    assert_eq!(shown["pulls"][0]["state"], "merged");

    let asked = http.sent().len();
    app.travel(3.hours());
    pull_requests::follow().await?;
    assert_eq!(http.sent().len(), asked);

    Ok(())
}

#[laravel::test]
async fn what_it_changes_only_loads_for_whoever_looks(app: Application) -> laravel::Result<()> {
    let (user, nano) = set_up().await?;
    let on_github = pull();
    let http = github(&on_github);
    let _fake = NanoAgent::fake()
        .script([shows(LINK), Reply::text("There.")])
        .prevent_stray_prompts();
    say(&nano, &user, "Show it").await?;
    let id = PullRequest::query().first_or_fail().await?.id;
    let address = format!("/nanos/{}?pull={id}", nano.id);
    let asked = http.sent().len();

    let page = app.get(&address).acting_as(&user).await;
    let page = page.assert_inertia();
    page.equals("pull.id", id).missing("changes");
    assert_eq!(http.sent().len(), asked);

    page.reload_only(&["changes"])
        .await
        .equals("changes.kind", "files")
        .equals("changes.head", HEAD)
        .equals("changes.files.0.path", "src/cart.ts")
        .equals("changes.files.0.lines", "@@ -1 +1,3 @@\n-old\n+secret plan\n+b\n+c")
        .equals("changes.files.1.is_big", false)
        .equals("changes.left_out", 0);

    // None of it stays here...
    let saved = serde_json::to_string(&PullRequest::query().first_or_fail().await?)?;
    assert!(!saved.contains("secret plan") && !saved.contains("cart.ts"), "{saved}");

    // A huge one isn't even asked for...
    on_github.lock().expect("lock")["additions"] = json!(500_000);
    let before = http.sent().len();
    page.reload_only(&["changes"]).await.equals("changes.kind", "too_big");
    assert!(
        http.sent()[before..]
            .iter()
            .all(|request| !request.url().contains("/files"))
    );

    // It's nobody else's, also with its number...
    let other = User::factory().create().await?;
    join(&other, nano.space_id).await?;
    app.get(&address)
        .acting_as(&other)
        .await
        .assert_inertia()
        .equals("pull", Value::Null)
        .reload_only(&["changes"])
        .await
        .equals("changes", Value::Null);

    Ok(())
}

#[laravel::test]
async fn a_nano_that_may_not_use_the_connection_gets_no_token(app: Application) -> laravel::Result<()> {
    let (user, nano) = set_up().await?;
    McpServer::query().update().all_nanos(false).await?;
    let http = github(&pull());
    let _fake = NanoAgent::fake()
        .script([shows(LINK), Reply::text("There.")])
        .prevent_stray_prompts();

    say(&nano, &user, "Show it").await?;

    http.assert_not_sent(|request| request.header("authorization").is_some());
    let shown = chat(&nano, &user).await?;
    assert_eq!(shown["pulls"][0]["state"], Value::Null);
    let id = shown["pulls"][0]["id"].as_u64().expect("an ID");
    app.get(format!("/nanos/{}?pull={id}", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .reload_only(&["changes"])
        .await
        .equals("changes.kind", "trouble");

    Ok(())
}
