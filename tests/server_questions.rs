//! What a connected server wants to know before it goes on with a call, such as Gmail before it sends a mail.

#[expect(dead_code, reason = "some of it is for other ways to answer")]
mod support;

use app::actions::transcripts::Transcript;
use app::actions::{chats, connections, nanos, routine_runs, runs};
use app::ai::{NanoAgent, Reviewer};
use app::models::{ApprovalMode, McpServer, Nano, NanoChoice, Run, RunStatus, User};
use app::services::mcp::MAX_TOOLS;
use app::testing::{owner, settle};
use laravel::ai::{self, Agent, Reply};
use laravel::db;
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;
use support::{Call, FakeServer, tool};

const TOOL: &str = "notes__search";

fn at_home() -> Application {
    app::testing::configure()
        .with_env("CONNECTIONS_ON_OWN_NETWORK", "true")
        .with_env("ANTHROPIC_API_KEY", "sk-ant-from-the-server")
        .with_env("SHARE_SERVER_MODEL", "true")
        .create()
}

/// The way Google asks before it sends a mail.
fn choices() -> Value {
    json!({ "approval_choice": {
        "type": "string",
        "title": "Send this email?",
        "enum": ["ALLOW_ONCE", "ALLOW_TOOL_ALWAYS", "DENY_ONCE"],
        "enumNames": ["Allow once", "Always allow", "Don't allow"],
    } })
}

struct Home {
    app: Application,
    user: User,
    nano: Nano,
    server: FakeServer,
}

impl Home {
    /// A nano that may use the server's tools without asking, and a server that asks by itself.
    async fn new(app: Application, call: Call) -> laravel::Result<Self> {
        let user = User::factory().create().await?;
        let nano = Nano::factory().of(&user).trusted().create().await?;
        nanos::open_conversation(&nano).await?;
        let server = FakeServer::start().await;
        app.post("/settings/connections")
            .acting_as(&user)
            .json(json!({ "name": "Notes", "address": server.address(), "sign_in": "none" }))
            .await
            .assert_redirect();
        let connected = McpServer::query().first_or_fail().await?;
        let seen: Vec<_> = connections::tools_of(&connected)
            .await?
            .into_iter()
            .map(|tool| (tool.id, tool.fingerprint))
            .collect();
        assert!(connections::review(&connected, &app::testing::login(), &seen, None).await?);
        server.change().call = call;

        Ok(Self {
            app,
            user,
            nano,
            server,
        })
    }

    async fn say(&self, text: &str) -> laravel::Result<()> {
        self.app
            .post(format!("/nanos/{}/messages", self.nano.id))
            .acting_as(&self.user)
            .json(json!({ "message": text }))
            .await
            .assert_redirect();

        settle(&self.nano).await
    }

    async fn cards(&self) -> laravel::Result<Vec<Value>> {
        let chat = serde_json::to_value(chats::load(&self.nano, owner(&self.nano).await?).await?)?;

        Ok(chat["cards"].as_array().cloned().unwrap_or_default())
    }

    async fn card(&self) -> laravel::Result<Value> {
        let cards = self.cards().await?;
        assert_eq!(cards.len(), 1, "{cards:?}");

        Ok(cards[0].clone())
    }

    async fn answer(&self, user: &User, card: &Value, more: Value) -> TestResponse {
        let calls: Vec<_> = questions(card).iter().map(|question| question["id"].clone()).collect();
        let mut body = json!({ "message_id": card["message_id"], "calls": calls, "approve": true });
        body.as_object_mut()
            .expect("an object")
            .extend(more.as_object().expect("an object").clone());

        self.app
            .post(format!("/nanos/{}/approvals", self.nano.id))
            .acting_as(user)
            .json(body)
            .await
    }

    /// Pick the same for all that's asked.
    async fn pick(&self, card: &Value, value: &str) -> laravel::Result<TestResponse> {
        let filled: Vec<_> = questions(card)
            .iter()
            .filter(|question| !question["inquiry"].is_null())
            .map(|question| {
                json!({ "call": question["id"], "form": "confirm", "field": "approval_choice", "value": value })
            })
            .collect();
        let response = self.answer(&self.user, card, json!({ "filled": filled })).await;
        settle(&self.nano).await?;

        Ok(response)
    }

    async fn status(&self) -> laravel::Result<RunStatus> {
        let run = Run::query()
            .filter(Run::nano_id.eq(self.nano.id))
            .order_by(Run::id.desc())
            .first_or_fail()
            .await?;

        Ok(run.status)
    }

    /// All that's in the conversation, as text to look something up in.
    async fn transcript(&self) -> laravel::Result<String> {
        let rows: Vec<(String,)> = db::table("agent_conversation_messages")
            .select(("payload",))
            .order_by("id")
            .get()
            .await?;

        Ok(rows.into_iter().map(|(payload,)| payload).collect())
    }
}

fn questions(card: &Value) -> &Vec<Value> {
    card["questions"].as_array().expect("questions")
}

fn searches() -> Reply {
    Reply::call(TOOL, json!({ "query": "milk" }))
}

#[laravel::test(app = at_home)]
async fn a_call_goes_on_with_what_its_owner_picked(app: Application) -> laravel::Result<()> {
    let home = Home::new(app, Call::Asks(choices())).await?;
    let _fake = NanoAgent::fake()
        .script([searches()])
        .script([Reply::text("It's sent.")])
        .prevent_stray_prompts();

    home.say("Send it").await?;

    assert_eq!(home.status().await?, RunStatus::Waiting);
    let card = home.card().await?;
    let [question] = questions(&card).as_slice() else {
        panic!("{card}");
    };
    let form = &question["inquiry"][0];
    assert_eq!(question["tool"], TOOL);
    assert_eq!(form["message"], "This goes to **ada@example.com**.");
    assert_eq!(form["fields"][0]["label"], "Send this email?");
    assert_eq!(
        form["fields"][0]["options"][1],
        json!({ "value": "ALLOW_TOOL_ALWAYS", "label": "Always allow" })
    );
    // Neither is anything for the page, and the server's rule isn't ours...
    assert!(!card.to_string().contains("only-the-server-reads-this"));
    assert_eq!(card["offer"], Value::Null);

    home.pick(&card, "ALLOW_TOOL_ALWAYS").await?.assert_redirect();

    assert_eq!(home.status().await?, RunStatus::Completed);
    let [asked, answered] = home.server.calls("tools/call").try_into().expect("two calls");
    let capability = "io.modelcontextprotocol/clientCapabilities";
    assert_eq!(
        asked["params"]["_meta"][capability],
        json!({ "elicitation": { "form": {} } })
    );
    assert_eq!(asked["params"]["name"], answered["params"]["name"]);
    assert_eq!(asked["params"]["arguments"], answered["params"]["arguments"]);
    assert_eq!(answered["params"]["requestState"], "only-the-server-reads-this");
    assert_eq!(
        answered["params"]["inputResponses"],
        json!({ "confirm": { "action": "accept", "content": { "approval_choice": "ALLOW_TOOL_ALWAYS" } } })
    );
    let transcript = home.transcript().await?;
    assert!(transcript.contains("Sent."));
    // The nano never reads that it had to wait...
    assert!(!transcript.contains("wants to ask your owner"));
    assert!(home.cards().await?.is_empty());

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_no_never_reaches_the_server(app: Application) -> laravel::Result<()> {
    let home = Home::new(app, Call::Asks(choices())).await?;
    let _fake = NanoAgent::fake()
        .script([searches()])
        .script([Reply::text("Then not.")])
        .prevent_stray_prompts();

    home.say("Send it").await?;
    let card = home.card().await?;
    home.answer(&home.user, &card, json!({ "approve": false }))
        .await
        .assert_redirect();
    settle(&home.nano).await?;

    assert_eq!(home.status().await?, RunStatus::Completed);
    assert_eq!(home.server.calls("tools/call").len(), 1);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_nano_leaves_what_its_owner_turned_down_at_the_server(app: Application) -> laravel::Result<()> {
    let home = Home::new(app, Call::Asks(choices())).await?;
    let _fake = NanoAgent::fake()
        .script([searches()])
        .script([Reply::text("Then not.")])
        .prevent_stray_prompts();

    home.say("Send it").await?;
    let card = home.card().await?;
    home.pick(&card, "DENY_ONCE").await?.assert_redirect();

    assert_eq!(home.status().await?, RunStatus::Completed);
    let transcript = home.transcript().await?;
    assert!(transcript.contains("Action canceled."));
    assert!(transcript.contains("don't try to get the same result another way"));

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_question_that_ran_out_is_asked_anew(app: Application) -> laravel::Result<()> {
    let home = Home::new(app, Call::Forgets(choices())).await?;
    let _fake = NanoAgent::fake()
        .script([searches()])
        .script([searches()])
        .script([Reply::text("It's sent.")])
        .prevent_stray_prompts();

    home.say("Send it").await?;
    let first = home.card().await?;
    home.pick(&first, "ALLOW_ONCE").await?.assert_redirect();

    // The nano hears that nothing was done, and its owner sees the question again...
    assert!(home.transcript().await?.contains("so this wasn't done"));
    assert_eq!(home.status().await?, RunStatus::Waiting);
    let second = home.card().await?;
    assert_ne!(first["message_id"], second["message_id"]);

    home.server.change().call = Call::Asks(choices());
    home.pick(&second, "ALLOW_ONCE").await?.assert_redirect();
    assert_eq!(home.status().await?, RunStatus::Completed);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_routine_does_not_wait_forever_for_an_answer(app: Application) -> laravel::Result<()> {
    let home = Home::new(app, Call::Asks(choices())).await?;
    let _fake = NanoAgent::fake()
        .script([searches()])
        .script([Reply::text("Nobody answered.")])
        .prevent_stray_prompts();

    home.say("Send it").await?;
    let card = home.card().await?;
    home.app.travel(1.hour());
    routine_runs::expire(&Run::query().first_or_fail().await?).await?;
    settle(&home.nano).await?;

    assert_eq!(home.status().await?, RunStatus::Completed);
    assert!(home.transcript().await?.contains("Nobody answered within"));
    home.pick(&card, "ALLOW_ONCE").await?.assert_status(409);
    assert_eq!(home.server.calls("tools/call").len(), 1);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_question_outlives_a_restart(app: Application) -> laravel::Result<()> {
    let home = Home::new(app, Call::Asks(choices())).await?;
    let _fake = NanoAgent::fake()
        .script([searches()])
        .script([Reply::text("It's sent.")])
        .prevent_stray_prompts();

    home.say("Send it").await?;
    let card = home.card().await?;
    // The server died before it was written down that the run waits...
    db::table("runs").update(db::values! { status: "running" }).await?;
    home.app.tick("recover-runs").await?;
    settle(&home.nano).await?;

    assert_eq!(home.card().await?, card);
    // Nothing went out again in the meantime...
    assert_eq!(home.server.calls("tools/call").len(), 1);

    home.pick(&card, "ALLOW_ONCE").await?.assert_redirect();
    assert_eq!(home.status().await?, RunStatus::Completed);
    assert_eq!(home.server.calls("tools/call").len(), 2);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn only_an_answer_that_fits_counts(app: Application) -> laravel::Result<()> {
    let home = Home::new(app, Call::Asks(choices())).await?;
    let _fake = NanoAgent::fake()
        .script([searches()])
        .script([Reply::text("It's sent.")])
        .prevent_stray_prompts();

    home.say("Send it").await?;
    let card = home.card().await?;
    let call = &questions(&card)[0]["id"];
    let filled = |value: &str| json!({ "filled": [{ "call": call, "form": "confirm", "field": "approval_choice", "value": value }] });

    // Not a plain yes, one for the whole request, one for good, nor a choice that nobody offered...
    for body in [
        json!({}),
        json!({ "for_request": true }),
        json!({ "always": true }),
        filled("ALLOW_EVERYTHING"),
    ] {
        home.answer(&home.user, &card, body).await.assert_status(422);
    }

    let stranger = User::factory().create().await?;
    home.answer(&stranger, &card, filled("ALLOW_ONCE"))
        .await
        .assert_not_found();

    let user = owner(&home.nano).await?;
    let message = card["message_id"].as_u64().expect("an ID");
    let calls = [call.as_str().expect("an ID").to_owned()];
    assert!(runs::answer(&home.nano, user, message, &calls, true).await.is_err());

    assert_eq!(home.status().await?, RunStatus::Waiting);
    assert_eq!(home.server.calls("tools/call").len(), 1);
    home.pick(&card, "ALLOW_ONCE").await?.assert_redirect();
    assert_eq!(home.status().await?, RunStatus::Completed);
    // The same answer never counts twice...
    home.pick(&card, "ALLOW_ONCE").await?.assert_status(409);
    assert_eq!(home.server.calls("tools/call").len(), 2);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn several_questions_of_one_step_are_one_card(app: Application) -> laravel::Result<()> {
    let home = Home::new(app, Call::Asks(choices())).await?;
    let both = Reply::calls(vec![
        (TOOL.to_owned(), json!({ "query": "a" })),
        (TOOL.to_owned(), json!({ "query": "b" })),
    ]);
    let _fake = NanoAgent::fake()
        .script([both])
        .script([Reply::text("Both are sent.")])
        .prevent_stray_prompts();

    home.say("Send them").await?;
    let card = home.card().await?;
    assert_eq!(questions(&card).len(), 2);

    home.pick(&card, "ALLOW_ONCE").await?.assert_redirect();
    assert_eq!(home.status().await?, RunStatus::Completed);
    assert_eq!(home.server.calls("tools/call").len(), 4);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn nobody_is_asked_for_a_password(app: Application) -> laravel::Result<()> {
    let fields = json!({ "pass": { "type": "string", "title": "Your password" } });
    let home = Home::new(app, Call::Asks(fields)).await?;
    let _fake = NanoAgent::fake()
        .script([searches(), Reply::text("I can't.")])
        .prevent_stray_prompts();

    home.say("Send it").await?;

    assert_eq!(home.status().await?, RunStatus::Completed);
    assert!(home.cards().await?.is_empty());
    assert!(home.transcript().await?.contains("something secret"));

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_server_can_ask_after_its_owner_said_yes_to_the_nano(app: Application) -> laravel::Result<()> {
    let home = Home::new(app, Call::Asks(choices())).await?;
    let mut user = home.user.clone();
    update!(user {
        approval_mode: ApprovalMode::Auto,
        approval_model_name: app::ai::chosen_model::server_model(),
    })
    .await?;
    NanoChoice::query().delete().await?;
    // One check, of the call. No model answers what the server asks...
    let _fake = ai::fake()
        .script::<NanoAgent>([searches()])
        .script::<Reviewer>([Reply::text(r#"{"decision":"pass","reason":"Fine."}"#)])
        .script::<NanoAgent>([Reply::text("It's sent.")])
        .prevent_stray_prompts();

    home.say("Send it").await?;

    let card = home.card().await?;
    assert!(!questions(&card)[0]["inquiry"].is_null());
    home.pick(&card, "ALLOW_ONCE").await?.assert_redirect();
    assert_eq!(home.status().await?, RunStatus::Completed);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn an_older_server_does_not_hear_that_it_may_ask(app: Application) -> laravel::Result<()> {
    let home = Home::new(app, Call::Says("Buy milk".to_owned())).await?;
    home.server.change().modern = false;
    let _fake = NanoAgent::fake()
        .script([searches(), Reply::text("Milk.")])
        .prevent_stray_prompts();

    home.say("What do I need?").await?;

    assert_eq!(home.status().await?, RunStatus::Completed);
    let seen = home.server.seen();
    assert!(seen.iter().all(|request| !request.body.contains("elicitation")));
    assert!(Transcript::load(&home.nano).await?.pending_approvals().is_empty());

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_question_with_nothing_to_fill_in_can_be_answered(app: Application) -> laravel::Result<()> {
    let home = Home::new(app, Call::Asks(json!({}))).await?;
    let _fake = NanoAgent::fake()
        .script([searches()])
        .script([Reply::text("It's done.")])
        .prevent_stray_prompts();

    home.say("Do it").await?;
    let card = home.card().await?;

    // A plain yes says nothing about having seen it...
    home.answer(&home.user, &card, json!({})).await.assert_status(422);
    home.answer(&home.user, &card, json!({ "filled": [] }))
        .await
        .assert_redirect();
    settle(&home.nano).await?;

    assert_eq!(home.status().await?, RunStatus::Completed);
    assert_eq!(home.server.calls("tools/call").len(), 2);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_server_can_ask_anew_instead_of_taking_an_answer(app: Application) -> laravel::Result<()> {
    let home = Home::new(app, Call::Renews(choices())).await?;
    let _fake = NanoAgent::fake()
        .script([searches()])
        .script([Reply::text("It's sent.")])
        .prevent_stray_prompts();

    home.say("Send it").await?;
    let first = home.card().await?;
    home.pick(&first, "ALLOW_ONCE").await?.assert_redirect();

    // The first answer isn't one to the new question...
    let second = home.card().await?;
    assert_ne!(first["message_id"], second["message_id"]);
    assert_eq!(home.status().await?, RunStatus::Waiting);
    home.pick(&first, "ALLOW_ONCE").await?.assert_status(409);
    assert_eq!(home.server.calls("tools/call").len(), 2);

    home.pick(&second, "ALLOW_ONCE").await?.assert_redirect();
    assert_eq!(home.status().await?, RunStatus::Completed);
    assert_eq!(home.server.calls("tools/call").len(), 3);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_tool_that_was_looked_up_can_ask_too(app: Application) -> laravel::Result<()> {
    let home = Home::new(app, Call::Asks(choices())).await?;
    home.server.change().tools = (1..MAX_TOOLS)
        .map(|index| tool(&format!("list_{index}"), "List something."))
        .chain([tool("send_message", "Send a mail.")])
        .collect();
    let connected = McpServer::query().first_or_fail().await?;
    home.app
        .post(format!("/settings/connections/{}/check", connected.id))
        .acting_as(&home.user)
        .await
        .assert_redirect();
    let seen: Vec<_> = connections::tools_of(&connected)
        .await?
        .into_iter()
        .map(|tool| (tool.id, tool.fingerprint))
        .collect();
    assert!(connections::review(&connected, &app::testing::login(), &seen, None).await?);
    let _fake = NanoAgent::fake()
        .script([
            Reply::call("find_tools", json!({ "query": "send_message" })),
            Reply::call("notes__send_message", json!({ "query": "milk" })),
        ])
        .script([Reply::text("It's sent.")])
        .prevent_stray_prompts();

    home.say("Send it").await?;
    let card = home.card().await?;
    home.pick(&card, "ALLOW_ONCE").await?.assert_redirect();

    assert_eq!(home.status().await?, RunStatus::Completed);
    assert_eq!(home.server.calls("tools/call").len(), 2);

    Ok(())
}
