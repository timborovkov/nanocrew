//! What guests of an artifact write to the nano that made it.

use app::actions::approvals::Gate;
use app::actions::artifact_data::{self, Change, Part};
use app::actions::guests::{self, Joined, Terms, Visit};
use app::actions::nanos::open_conversation;
use app::actions::sources::Rewrite;
use app::actions::{approval_queue, chats, guest_chats, invites, members, memories, nanos, pages, runs, waiting};
use app::ai::NanoAgent;
use app::ai::repeats::STEPS_FOR_GUESTS;
use app::models::{
    ApprovalRule, Effect, GuestMessage, GuestRole, ModelConnection, Nano, Page, PageGuest, PageKind, Provider,
    RuleKind, Run, RunStatus, SpaceMember, Trigger, User,
};
use app::services::feed::{Audience, Feed, FeedEvent};
use app::services::sandbox::{Browser, Sandbox};
use app::testing::{join, login, owner, settle};
use laravel::ai::{Agent, Reply};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

const APP: &str = "<!doctype html><h1>Trip</h1><script>nanocrew.shared.get('votes')</script>";
/// Something of each kind that a guest must never read.
const SECRETS: [&str; 3] = ["the merger", "a secret plan", "nobody knows this"];

/// A server with a model that only whoever runs it may use.
fn with_a_key_of_its_own() -> Application {
    app::testing::configure()
        .with_envs([("SHARE_SERVER_MODEL", "false"), ("ANTHROPIC_API_KEY", "sk-ant-server")])
        .create()
}

struct Home {
    app: Application,
    ann: User,
    ben: User,
    nano: Nano,
    page: Page,
}

struct Joiner {
    guest: PageGuest,
    token: String,
}

impl Home {
    async fn new(app: Application) -> laravel::Result<Self> {
        Self::with(app, PageKind::Html, APP).await
    }

    async fn with(app: Application, kind: PageKind, source: &str) -> laravel::Result<Self> {
        app.swap(Sandbox::fake());
        let ann = User::factory().create().await?;
        let ben = User::factory().create().await?;
        let nano = Nano::factory()
            .of(&ann)
            .state(|nano, _| nano.job(format!("Look after {}.", SECRETS[0])))
            .create()
            .await?;
        open_conversation(&nano).await?;
        join(&ben, nano.space_id).await?;
        memories::save(nano.space_id, Some(nano.id), &ann, SECRETS[1]).await?;
        let page = make(&nano, kind, source).await?;

        Ok(Self {
            app,
            ann,
            ben,
            nano,
            page,
        })
    }

    async fn joiner(&self, name: &str, role: GuestRole) -> laravel::Result<Joiner> {
        let terms = Terms {
            role,
            days: Some(7),
            most_uses: Some(1),
        };
        let (_, link) = guests::invite(&self.page, &login(), &self.ann, terms)
            .await?
            .expect("a link");
        let Joined::In(token) = guests::join(self.page.id, &invites::hash(&link), name).await? else {
            panic!("the link didn't work");
        };
        let (Visit { guest, .. }, _) = guests::let_in(self.page.id, &token).await?.expect("a guest");

        Ok(Joiner { guest, token })
    }

    async fn write(&self, by: &Joiner, text: &str) -> TestResponse {
        self.app
            .post(format!("/guest/{}/messages", self.page.id))
            .cookie("guest", &by.token)
            .json(json!({ "text": text }))
            .await
    }

    /// Write, and wait for the nano.
    async fn ask(&self, by: &Joiner, text: &str) -> laravel::Result<Run> {
        self.write(by, text).await.assert_redirect();
        settle(&self.nano).await?;

        Run::query().order_by(Run::id.desc()).first_or_fail().await
    }

    /// What a guest's page knows of the chat.
    async fn chat(&self, by: &Joiner) -> Value {
        let response = self
            .app
            .get(format!("/guest/{}", self.page.id))
            .cookie("guest", &by.token)
            .await;
        response.assert_ok();

        props(&response.text())["guestChat"].clone()
    }

    async fn latest(&self) -> laravel::Result<Page> {
        Page::find_or_fail(self.page.id).await
    }

    async fn source(&self) -> laravel::Result<String> {
        Ok(pages::latest(&self.latest().await?).await?.source.expect("a source"))
    }
}

async fn make(nano: &Nano, kind: PageKind, source: &str) -> laravel::Result<Page> {
    pages::make_source(nano, &Sandbox::fake(), kind, None, "Trip", source.to_owned(), false).await
}

/// Everything a page sends to the browser as data.
fn props(html: &str) -> Value {
    let start = html.find("<script data-page").expect("a page");
    let json = &html[start..];
    let json = &json[json.find('>').expect("its end") + 1..json.find("</script>").expect("an end")];

    serde_json::from_str::<Value>(json).expect("JSON")["props"].clone()
}

async fn member(user: &User, nano: &Nano) -> laravel::Result<SpaceMember> {
    SpaceMember::query()
        .filter(SpaceMember::user_id.eq(user.id))
        .filter(SpaceMember::space_id.eq(nano.space_id))
        .first_or_fail()
        .await
}

/// Have someone's nanos use a model of their own.
async fn give_model(user: &User, provider: Provider) -> laravel::Result<()> {
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, user)
        .state(move |connection, _| connection.provider(provider))
        .create()
        .await?;
    let mut user = User::find_or_fail(user.id).await?;

    update!(user {
        model_connection_id: Some(connection.id),
        model_name: Some("a-model".to_owned()),
    })
    .await
}

/// What the last call came to, as its nano read it.
async fn result() -> laravel::Result<String> {
    db::query!("SELECT payload FROM agent_conversation_messages WHERE role = 'tool' ORDER BY id DESC LIMIT 1")
        .scalar()
        .await
        .map(Option::unwrap_or_default)
}

#[laravel::test]
async fn a_guest_writes_and_only_they_and_whoever_pays_read_it(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let otto = home.joiner("Otto", GuestRole::Participant).await?;
    let _fake = NanoAgent::fake().script([Reply::text("It's on Friday.")]);

    let before = home.chat(&mia).await;
    assert_eq!(
        (&before["reader"], &before["left"]),
        (&json!(home.ann.name), &json!(30))
    );
    let run = home.ask(&mia, "When is the train?").await?;

    assert_eq!(
        (run.user_id, run.guest_id, run.trigger, run.status),
        (home.ann.id, Some(mia.guest.id), Trigger::Guest, RunStatus::Completed)
    );
    assert!(run.outside);

    let chat = home.chat(&mia).await;
    assert_eq!(chat["turns"][0]["text"], "When is the train?");
    assert_eq!(chat["turns"][0]["answers"], json!(["It's on Friday."]));
    assert_eq!(
        (&chat["turns"][0]["progress"], &chat["left"]),
        (&json!("done"), &json!(29))
    );
    assert_eq!(home.chat(&otto).await["turns"], json!([]));

    // Whoever pays reads it, and nobody else in the space...
    let address = format!("/guests/{}/chat", mia.guest.id);
    let read = home.app.get(&address).acting_as(&home.ann).await.assert_ok().json();
    assert_eq!(read["turns"][0]["answers"], json!(["It's on Friday."]));
    home.app.get(&address).acting_as(&home.ben).await.assert_not_found();

    // And it's no part of the nano's own chat, for anyone...
    for person in [&home.ann, &home.ben] {
        let own = serde_json::to_string(&chats::load(&home.nano, person).await?)?;
        assert!(!own.contains("the train") && !own.contains("Friday"), "{own}");
        let shown = home
            .app
            .get(format!("/nanos/{}", home.nano.id))
            .acting_as(person)
            .await
            .text();
        assert!(!shown.contains("the train"));
    }

    Ok(())
}

#[laravel::test]
async fn a_viewer_cannot_write(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let vera = home.joiner("Vera", GuestRole::Viewer).await?;

    home.write(&vera, "Hi").await.assert_forbidden();
    home.app
        .delete(format!("/guest/{}/messages", home.page.id))
        .cookie("guest", &vera.token)
        .await
        .assert_forbidden();

    // They don't even hear that there's someone to write to...
    assert_eq!(home.chat(&vera).await, Value::Null);
    assert_eq!(Run::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_nano_has_nothing_there_but_the_artifact(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Hi.".to_owned());
    runs::enqueue(&home.nano, owner(&home.nano).await?, Trigger::Message, SECRETS[2]).await?;
    settle(&home.nano).await?;

    for (role, expected) in [
        (
            GuestRole::Participant,
            vec![
                "answer_comment",
                "look_at_page",
                "read_artifact_data",
                "read_result",
                "save_artifact_data",
            ],
        ),
        (
            GuestRole::Editor,
            vec![
                "answer_comment",
                "change_artifact",
                "look_at_page",
                "read_artifact_data",
                "read_result",
                "save_artifact_data",
            ],
        ),
    ] {
        let joiner = home.joiner("Mia", role).await?;
        let run = home.ask(&joiner, "What do you know?").await?;
        let agent = NanoAgent::new(home.nano.clone(), Gate::of(&run), Browser::Offline)
            .for_guest(guest_chats::visitor(run.guest_id).await?);
        let tools = agent.tools();
        let mut tools: Vec<_> = tools
            .as_slice()
            .iter()
            .map(|tool| tool.definition().name().to_owned())
            .collect();
        tools.sort();
        assert_eq!(tools, expected, "{role:?}");

        let told = agent.instructions();

        for secret in SECRETS {
            assert!(!told.contains(secret), "{told}");
        }

        assert!(!told.contains(&home.ann.name) && !told.contains("owner"), "{told}");
    }

    Ok(())
}

#[laravel::test]
async fn other_tools_do_nothing_for_a_guest(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;

    for (tool, arguments) in [
        ("recall_memory", json!({ "query": "plan" })),
        ("run_command", json!({ "command": "ls" })),
        ("change_artifact", json!({ "revision": 1, "source": "<p>Gone</p>" })),
        ("list_pages", json!({})),
        ("search_chat", json!({ "query": "merger" })),
    ] {
        let _fake = NanoAgent::fake().script([Reply::call(tool, arguments), Reply::text("I can't.")]);
        home.ask(&mia, "Do it").await?;
        let result = result().await?;
        assert!(!SECRETS.iter().any(|secret| result.contains(secret)), "{result}");
    }

    assert_eq!(home.source().await?, APP);

    Ok(())
}

#[laravel::test]
async fn a_participant_has_it_change_what_everyone_shares(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let entry = |key: &str, value: &str| Change {
        key: key.to_owned(),
        value: Some(value.to_owned()),
        seen: Some(0),
    };

    for (part, value) in [
        (Part::Own((&home.ann).into()), "\"only Ann's\""),
        (Part::Own((&mia.guest).into()), "\"only Mia's\""),
        (Part::Shared, "3"),
    ] {
        artifact_data::save(&home.page, part, vec![entry("votes", value)])
            .await?
            .expect("saved");
    }

    let _fake = NanoAgent::fake().script([
        Reply::call("read_artifact_data", json!({ "own": true })),
        Reply::text("Read."),
    ]);
    home.ask(&mia, "What did I save?").await?;
    let read = result().await?;
    assert!(read.contains("only Mia's") && !read.contains("only Ann's"), "{read}");

    // The mode in which everything is asked doesn't matter here, because they could do the same by hand...
    let version = artifact_data::entries(&home.page, Part::Shared).await?["votes"].version;
    let change = json!([{ "key": "votes", "value": "4", "version": version }]);
    let _fake = NanoAgent::fake().script([
        Reply::call("save_artifact_data", json!({ "changes": change })),
        Reply::text("Done."),
    ]);
    home.ask(&mia, "Count me in").await?;
    let now = artifact_data::entries(&home.page, Part::Shared).await?;
    assert_eq!(now["votes"].value, "4");

    Ok(())
}

#[laravel::test]
async fn an_editor_has_it_changed_and_goes_back(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let first = APP.replace("Trip", "Before anyone was invited");
    pages::change_source(
        &home.nano,
        None,
        &home.page,
        1,
        None,
        Rewrite::Whole(first.into()),
        false,
    )
    .await?;
    let eve = home.joiner("Eve", GuestRole::Editor).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;

    let edits = json!([{ "find": "Before anyone was invited", "replace": "Our trip" }]);
    let _fake = NanoAgent::fake().script([
        Reply::call("change_artifact", json!({ "revision": 2, "edits": edits })),
        Reply::text("Done."),
    ]);
    home.ask(&eve, "Call it our trip").await?;
    assert!(home.source().await?.contains("Our trip"));
    assert!(
        pages::latest(&home.latest().await?).await?.outside,
        "a guest asked for it"
    );

    let address = format!("/guest/{}", home.page.id);
    let seen = |by: &Joiner, query: &str| home.app.get(format!("{address}{query}")).cookie("guest", &by.token);
    let listed = props(&seen(&eve, "").await.text())["versions"].clone();
    let numbers: Vec<_> = listed
        .as_array()
        .expect("versions")
        .iter()
        .map(|version| version["number"].clone())
        .collect();
    assert_eq!(numbers, [json!(3), json!(2)], "{listed}");
    seen(&eve, "?revision=2").await.assert_ok();

    // What it said before there were guests isn't for them, and the others don't hear of any...
    seen(&eve, "?revision=1").await.assert_not_found();

    for query in ["", "?revision=1", "?revision=2"] {
        let page = props(&seen(&mia, query).await.assert_ok().text());
        assert!(page["shown"]["source"].to_string().contains("Our trip"), "{query}");
        assert_eq!(page["shown"]["number"], Value::Null);
        assert_eq!(page["versions"], Value::Null);
    }

    let restore = |by: &Joiner, revision: u32| {
        home.app
            .post(format!("{address}/versions"))
            .cookie("guest", &by.token)
            .json(json!({ "revision": revision }))
    };
    restore(&mia, 2).await.assert_forbidden();
    restore(&eve, 1).await.assert_not_found();
    assert_eq!(home.latest().await?.revision, 3);
    restore(&eve, 2).await.assert_redirect();
    assert!(home.source().await?.contains("Before anyone was invited"));

    Ok(())
}

#[laravel::test]
async fn what_it_said_while_nobody_could_open_it_stays_in_the_space(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let old = home.joiner("Eve", GuestRole::Editor).await?;
    assert_eq!(home.latest().await?.guests_since, Some(1));
    guests::remove(&old.guest).await?;

    let text = APP.replace("Trip", "Only for us");
    pages::change_source(
        &home.nano,
        None,
        &home.page,
        1,
        None,
        Rewrite::Whole(text.into()),
        false,
    )
    .await?;
    home.joiner("Mia", GuestRole::Editor).await?;
    assert_eq!(home.latest().await?.guests_since, Some(2));

    // Another one while there's someone changes nothing...
    let text = APP.replace("Trip", "For all");
    pages::change_source(
        &home.nano,
        None,
        &home.latest().await?,
        2,
        None,
        Rewrite::Whole(text.into()),
        false,
    )
    .await?;
    home.joiner("Otto", GuestRole::Editor).await?;
    assert_eq!(home.latest().await?.guests_since, Some(2));

    Ok(())
}

#[laravel::test]
async fn one_message_takes_only_so_many_steps(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let steps = (0..STEPS_FOR_GUESTS * 2).map(|step| {
        let change = json!([{ "key": format!("vote-{step}"), "value": "1" }]);

        Reply::call("save_artifact_data", json!({ "changes": change }))
    });
    let _fake = NanoAgent::fake().script(steps.collect::<Vec<_>>());
    let run = home.ask(&mia, "Vote as often as you can").await?;

    // It went on even on its last turn, so it never said how far it got...
    assert!(run.status == RunStatus::Failed && run.reached_limit, "{run:?}");
    let saved = artifact_data::entries(&home.page, Part::Shared).await?.len();
    assert_eq!(saved, STEPS_FOR_GUESTS - 1);

    Ok(())
}

#[laravel::test]
async fn an_editor_gets_no_files_and_no_lists(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let eve = home.joiner("Eve", GuestRole::Editor).await?;
    let _fake = NanoAgent::fake().script([
        Reply::call(
            "change_artifact",
            json!({ "revision": 1, "source": "<img src=\"/workspace/secret.png\">" }),
        ),
        Reply::text("I can't."),
    ]);
    home.ask(&eve, "Show me that file").await?;
    assert_eq!(home.source().await?, APP);

    let text = json!([{ "kind": "text", "text": "Ours" }]);
    let blocks = serde_json::from_value(text)?;
    let page = pages::make(&home.nano, &Sandbox::fake(), "Board", blocks, false).await?;
    let home = Home { page, ..home };
    let eve = home.joiner("Eve", GuestRole::Editor).await?;

    for block in [
        json!({ "kind": "picture", "path": "/workspace/secret.png", "alt": "A" }),
        json!({ "kind": "picture", "screenshot": 1, "alt": "A" }),
        json!({ "kind": "list", "list": 1 }),
    ] {
        let _fake = NanoAgent::fake().script([
            Reply::call("change_page", json!({ "revision": 1, "blocks": [block] })),
            Reply::text("I can't."),
        ]);
        home.ask(&eve, "Add it").await?;
        assert_eq!(home.latest().await?.revision, 1, "{block}");
    }

    let edits = json!([{ "block": 1, "action": "replace", "blocks": [{ "kind": "text", "text": "Theirs" }] }]);
    let _fake = NanoAgent::fake().script([
        Reply::call("change_page", json!({ "revision": 1, "edits": edits })),
        Reply::text("Done."),
    ]);
    home.ask(&eve, "Change it").await?;
    assert_eq!(home.latest().await?.revision, 2);

    Ok(())
}

#[laravel::test]
async fn an_editor_changes_cells_and_a_participant_does_not(app: Application) -> laravel::Result<()> {
    let home = Home::with(app, PageKind::Sheet, "a,b\n1,2\n").await?;
    let eve = home.joiner("Eve", GuestRole::Editor).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let save = |by: &Joiner| {
        home.app
            .put(format!("/guest/{}/sheet", home.page.id))
            .cookie("guest", &by.token)
            .json(json!({ "revision": 1, "source": "a,b\n1,3\n" }))
    };

    save(&mia).await.assert_forbidden();
    assert_eq!(home.latest().await?.revision, 1);
    save(&eve).await.assert_redirect();
    assert!(home.source().await?.contains("1,3"));
    // Its nano reads a stranger's words there from now on...
    assert!(pages::latest(&home.latest().await?).await?.outside);

    Ok(())
}

#[laravel::test]
async fn there_is_a_limit_for_each_day(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let otto = home.joiner("Otto", GuestRole::Participant).await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Hi.".to_owned());
    let limit = |by: &User, a_day: u32| {
        home.app
            .put(format!("/pages/{}/guest-limit", home.page.id))
            .acting_as(by)
            .json(json!({ "messages_a_day": a_day }))
    };
    limit(&home.ben, 9).await.assert_forbidden();
    limit(&home.ann, 2).await.assert_redirect();

    home.ask(&mia, "One").await?;
    home.ask(&mia, "Two").await?;
    home.write(&mia, "Three").await.assert_status(422);
    assert_eq!(home.chat(&mia).await["why_not"], "used_up");

    // Each has their own, and a day later there are new ones...
    home.ask(&otto, "One").await?;
    GuestMessage::query()
        .update()
        .created_at(laravel::now().timestamp() - std::time::Duration::from_hours(25))
        .await?;
    home.ask(&mia, "Three").await?;

    limit(&home.ann, 0).await.assert_redirect();
    home.write(&otto, "Two").await.assert_status(422);
    assert_eq!(home.chat(&otto).await["why_not"], "off");

    Ok(())
}

#[laravel::test]
async fn an_open_page_hears_who_may_write_by_now(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let (visit, _) = guests::let_in(home.page.id, &mia.token).await?.expect("a guest");
    let mut events = visit.follow().await?;

    guest_chats::limit(&home.page, &login(), 0).await?;

    let heard = tokio::time::timeout(std::time::Duration::from_secs(5), events.next())
        .await
        .expect("an event")?;
    assert!(matches!(heard, Some(FeedEvent::GuestChatChanged { .. })), "{heard:?}");

    Ok(())
}

#[laravel::test]
async fn one_message_at_a_time(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    create!(ApprovalRule {
        user_id: home.ann.id,
        kind: RuleKind::Tool,
        value: "save_artifact_data",
        effect: Effect::Ask,
    })
    .await?;
    let change = json!([{ "key": "votes", "value": "4" }]);
    let _fake = NanoAgent::fake().script([
        Reply::call("save_artifact_data", json!({ "changes": change })),
        Reply::text("Done."),
    ]);
    let run = home.ask(&mia, "Count me in").await?;
    assert_eq!(run.status, RunStatus::Waiting);
    home.write(&mia, "And?").await.assert_status(422);
    let chat = home.chat(&mia).await;
    assert_eq!(
        (&chat["why_not"], &chat["turns"][0]["progress"]),
        (&json!("busy"), &json!("waiting"))
    );

    // It's nothing the payer's own work goes by...
    let own = runs::enqueue(&home.nano, owner(&home.nano).await?, Trigger::Message, "Hi").await?;
    assert!(waiting::elsewhere(&home.nano, &own).await?.is_empty());
    settle(&home.nano).await?;

    // Only whoever pays gets to see what it waits for, with who it's for...
    let waiting = serde_json::to_value(approval_queue::load(&home.ann).await?)?;
    assert_eq!(waiting[0]["guest"]["name"], "Mia");
    assert!(approval_queue::load(&home.ben).await?.is_empty());

    let question = &waiting[0]["card"];
    let answer = json!({
        "message_id": run.waits_in,
        "calls": [question["questions"][0]["id"]],
        "approve": true,
    });
    let say_yes = |by: &User| {
        home.app
            .post(format!("/nanos/{}/approvals", home.nano.id))
            .acting_as(by)
            .json(answer.clone())
    };
    say_yes(&home.ben).await;
    settle(&home.nano).await?;
    assert_eq!(Run::find_or_fail(run.id).await?.status, RunStatus::Waiting);
    say_yes(&home.ann).await.assert_redirect();
    settle(&home.nano).await?;
    assert_eq!(Run::find_or_fail(run.id).await?.status, RunStatus::Completed);
    assert_eq!(
        artifact_data::entries(&home.page, Part::Shared).await?["votes"].value,
        "4"
    );

    Ok(())
}

#[laravel::test]
async fn ending_access_ends_what_the_nano_does_for_them(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    create!(ApprovalRule {
        user_id: home.ann.id,
        kind: RuleKind::Tool,
        value: "save_artifact_data",
        effect: Effect::Ask,
    })
    .await?;
    let change = json!([{ "key": "votes", "value": "4" }]);

    for way in ["remove", "leave", "lower", "stop", "delete"] {
        let mia = home.joiner("Mia", GuestRole::Participant).await?;
        let _fake = NanoAgent::fake().script([
            Reply::call("save_artifact_data", json!({ "changes": change })),
            Reply::text("Done."),
        ]);
        let run = home.ask(&mia, "Count me in").await?;
        assert_eq!(run.status, RunStatus::Waiting);
        let row = format!("/guests/{}", mia.guest.id);

        match way {
            "remove" => home.app.delete(&row).acting_as(&home.ann).await,
            "lower" => {
                home.app
                    .patch(&row)
                    .acting_as(&home.ann)
                    .json(json!({ "role": "viewer" }))
                    .await
            }
            "stop" => home.app.delete(format!("{row}/chat")).acting_as(&home.ann).await,
            "delete" => {
                home.app
                    .delete(format!("/pages/{}", home.page.id))
                    .acting_as(&home.ann)
                    .await
            }
            _ => {
                home.app
                    .delete(format!("/guest/{}", home.page.id))
                    .cookie("guest", &mia.token)
                    .await
            }
        }
        .assert_redirect();

        let left = Run::find(run.id).await?.map(|run| run.status);
        let expected = ["lower", "stop"].contains(&way).then_some(RunStatus::Stopped);
        assert_eq!(left, expected, "{way}");

        // What they said goes with them...
        let kept: u64 = db::query!("SELECT COUNT(*) FROM agent_conversations WHERE id LIKE 'guest-%'")
            .scalar()
            .await?
            .unwrap_or_default();
        assert_eq!(kept, u64::from(expected.is_some()), "{way}");
        PageGuest::query()
            .filter(PageGuest::id.eq(mia.guest.id))
            .delete()
            .await?;
        app::actions::guest_chats::sweep().await?;
    }

    Ok(())
}

#[laravel::test]
async fn someone_else_has_to_pay_once_the_inviter_left(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Hi.".to_owned());
    home.ask(&mia, "Only for Ann").await?;

    members::make_owner(&member(&home.ben, &home.nano).await?, &login()).await?;
    assert!(members::remove(&member(&home.ann, &home.nano).await?, &home.ben).await?);

    assert_eq!(Run::query().count().await?, 0);
    let chat = home.chat(&mia).await;
    assert_eq!((&chat["why_not"], &chat["reader"]), (&json!("nobody"), &Value::Null));
    assert_eq!(chat["turns"], json!([]));
    home.write(&mia, "Hello?").await.assert_status(422);

    let address = format!("/guests/{}/chat", mia.guest.id);
    home.app.post(&address).acting_as(&home.ben).await.assert_redirect();
    home.app.post(&address).acting_as(&home.ben).await.assert_status(409);
    let run = home.ask(&mia, "For Ben").await?;
    assert_eq!((run.user_id, run.status), (home.ben.id, RunStatus::Completed));

    // He never gets to read what was only for her...
    let read = home.app.get(&address).acting_as(&home.ben).await.assert_ok().text();
    assert!(read.contains("For Ben") && !read.contains("Only for Ann"), "{read}");
    assert_eq!(home.chat(&mia).await["reader"], json!(home.ben.name));

    Ok(())
}

#[laravel::test]
async fn whoever_lets_a_viewer_write_pays_for_it(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let vera = home.joiner("Vera", GuestRole::Viewer).await?;
    members::make_owner(&member(&home.ben, &home.nano).await?, &login()).await?;
    let change = |by: &User, role: &str| {
        home.app
            .patch(format!("/guests/{}", vera.guest.id))
            .acting_as(by)
            .json(json!({ "role": role }))
    };
    change(&home.ben, "participant").await.assert_redirect();
    assert_eq!(home.chat(&vera).await["reader"], json!(home.ben.name));

    // Someone who pays already goes on doing that...
    change(&home.ann, "editor").await.assert_redirect();
    assert_eq!(home.chat(&vera).await["reader"], json!(home.ben.name));

    Ok(())
}

#[laravel::test]
async fn a_chatgpt_plan_answers_no_guests(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    give_model(&home.ann, Provider::ChatGpt).await?;
    let mut ann = User::find_or_fail(home.ann.id).await?;

    assert_eq!(home.chat(&mia).await["why_not"], "unavailable");
    home.write(&mia, "Hi").await.assert_status(422);
    assert_eq!(Run::query().count().await?, 0);

    // One with a key to go on with is enough...
    let other = ModelConnection::factory()
        .for_(ModelConnection::user, &home.ann)
        .state(|connection, _| connection.provider(Provider::Anthropic))
        .create()
        .await?;
    update!(ann {
        backup_connection_id: Some(other.id),
        backup_model_name: Some("claude-a".to_owned()),
    })
    .await?;
    assert_eq!(home.chat(&mia).await["why_not"], Value::Null);

    Ok(())
}

#[laravel::test(app = with_a_key_of_its_own)]
async fn guests_get_the_servers_model_only_from_whoever_may_use_it(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let can_answer = async |viewer: &User| -> laravel::Result<Value> {
        Ok(json!(guests::shared(&home.page, viewer).await?)["costs"]["can_answer"].clone())
    };
    assert_eq!(home.chat(&mia).await["why_not"], Value::Null);
    assert_eq!(can_answer(&home.ann).await?, true);

    // Nobody finds that out by a message that fails...
    let mut guest = PageGuest::find_or_fail(mia.guest.id).await?;
    update!(guest {
        invited_by: Some(home.ben.id)
    })
    .await?;
    assert_eq!(home.chat(&mia).await["why_not"], "unavailable");
    assert_eq!(can_answer(&home.ben).await?, false);
    home.write(&mia, "Hi").await.assert_status(422);
    assert_eq!(GuestMessage::query().count().await?, 0);

    give_model(&home.ben, Provider::Anthropic).await?;
    assert_eq!(home.chat(&mia).await["why_not"], Value::Null);
    assert_eq!(can_answer(&home.ben).await?, true);

    Ok(())
}

#[laravel::test]
async fn an_open_conversation_knows_when_to_read_again(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Hi.".to_owned());
    let latest = async |viewer: &User| -> laravel::Result<Value> {
        Ok(json!(guests::shared(&home.page, viewer).await?)["guests"][0]["latest"].clone())
    };
    assert_eq!(latest(&home.ann).await?, Value::Null);

    home.ask(&mia, "One").await?;
    let first = latest(&home.ann).await?;
    home.ask(&mia, "Two").await?;
    let second = latest(&home.ann).await?;
    assert!(
        first.is_string() && second.is_string() && first != second,
        "{first} {second}"
    );

    // That something was said is only for whoever pays...
    assert_eq!(latest(&home.ben).await?, Value::Null);

    Ok(())
}

#[laravel::test]
async fn nobody_else_hears_that_a_guest_writes(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let mut events = laravel::resolve::<Feed>().await?.subscribe();
    let _fake = NanoAgent::fake().reply_with(|_| "Hi.".to_owned());
    home.ask(&mia, "Hello").await?;
    let mut told = 0;

    while let Ok(envelope) = events.try_recv() {
        match envelope.audience {
            Audience::Guest(id) => assert_eq!(id, mia.guest.id),
            Audience::Person(person) => assert_eq!(person.id(), home.ann.id),
            other => panic!("{other:?} hears {:?}", envelope.event),
        }

        told += usize::from(matches!(envelope.event, FeedEvent::GuestChatChanged { .. }));
    }

    assert!(told >= 2);

    Ok(())
}

#[laravel::test]
async fn a_guest_hears_nothing_of_why_it_failed(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Hi.".to_owned());
    let mut run = home.ask(&mia, "Hello").await?;
    update!(run {
        status: RunStatus::Failed,
        error: Some("Your key ran out of credit.".to_owned()),
    })
    .await?;

    let chat = home.chat(&mia).await;
    assert_eq!(chat["turns"][0]["progress"], "failed");
    assert!(!chat.to_string().contains("credit"), "{chat}");
    let read = home
        .app
        .get(format!("/guests/{}/chat", mia.guest.id))
        .acting_as(&home.ann)
        .await
        .text();
    assert!(read.contains("ran out of credit"));

    Ok(())
}

#[laravel::test]
async fn deleting_a_nano_leaves_no_conversation(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Hi.".to_owned());
    home.ask(&mia, "Hello").await?;

    nanos::retire(home.nano, &Sandbox::fake(), false, None).await?;

    for table in [
        "agent_conversations",
        "agent_conversation_messages",
        "runs",
        "page_guests",
    ] {
        assert_eq!(db::table(table).count().await?, 0, "{table}");
    }

    Ok(())
}
