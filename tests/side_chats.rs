//! More chats with one nano, and that what happens in one never touches another.

use std::time::Duration;

use app::actions::approvals::Gate;
use app::actions::groups::present;
use app::actions::nanos::open_conversation;
use app::actions::{
    awaited_commands, chats, crew, delegation, members, nanos, own_commands, pages, replies, runs, search, side_chats,
    subagents,
};
use app::ai::NanoAgent;
use app::ai::team::Team;
use app::models::{
    ApprovalMode, AwaitedCommand, ChatId, CodingSession, Exchange, Nano, OwnCommand, OwnCommandState, OwnComputer,
    Person, Question, QuestionStatus, QueuedMessage, Room, Run, RunStatus, SideChat, SpaceMember, Subagent, Trigger,
    User,
};
use app::services::feed::{Feed, FeedEvent};
use app::services::sandbox::{Browser, Sandbox};
use app::testing::{join, settle_all, space_of};
use laravel::ai::{Agent, Reply};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use serde_json::Value;

fn with_more_chats() -> Application {
    app::testing::configure().with_env("MORE_CHATS", "true").create()
}

async fn nano() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = named(&user, "Pip").await?;

    Ok((user, nano))
}

async fn named(user: &User, name: &str) -> laravel::Result<Nano> {
    let mut nano = Nano::factory().of(user).trusted().create().await?;
    update!(nano { name: name }).await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

/// Another chat that someone has already written in, without the nano having answered.
async fn chat(nano: &Nano, user: &User, title: &str) -> laravel::Result<SideChat> {
    let mut chat = side_chats::open(nano, user).await?;
    update!(chat {
        title: title,
        used_at: Some(laravel::now().timestamp())
    })
    .await?;

    Ok(chat)
}

/// The nano as it is in a chat.
async fn there(nano: &Nano, chat: &SideChat) -> laravel::Result<Nano> {
    Ok(present(nano, ChatId::Side(chat.id)).await?.expect("the nano there"))
}

async fn write(app: &Application, user: &User, path: &str, text: &str) {
    app.post(format!("{path}/messages"))
        .acting_as(user)
        .json(json!({ "message": text }))
        .await
        .assert_redirect();
}

async fn queue(app: &Application, user: &User, path: &str, text: &str) {
    app.post(format!("{path}/messages"))
        .acting_as(user)
        .json(json!({ "message": text, "queued": true }))
        .await
        .assert_redirect();
}

async fn post(app: &Application, user: &User, path: &str) -> TestResponse {
    app.post(path).acting_as(user).await
}

fn path(chat: &SideChat) -> String {
    format!("/chats/{}", chat.id)
}

fn home(nano: &Nano) -> String {
    format!("/nanos/{}", nano.id)
}

async fn shown(nano: &Nano, user: &User) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, user).await?)?)
}

/// What was said in a chat, oldest first.
async fn said(nano: &Nano, user: &User) -> laravel::Result<Vec<String>> {
    let chat = shown(nano, user).await?;

    Ok(chat["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .filter_map(|entry| entry["text"].as_str().map(str::to_owned))
        .collect())
}

/// Each run with the chat it's in, in the order they came.
async fn work() -> laravel::Result<Vec<(Room, RunStatus)>> {
    let runs = Run::query().order_by(Run::id.asc()).get().await?;

    Ok(runs.into_iter().map(|run| (run.room, run.status)).collect())
}

async fn until_it_runs(sandbox: &Sandbox, commands: usize) {
    for _ in 0..3_000 {
        if sandbox.commands().len() >= commands {
            return;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the command never started");
}

fn runs_ls() -> Reply {
    Reply::call("run_command", json!({ "command": "ls" }))
}

/// What the sidebar has under a nano.
async fn listed(user: &User) -> laravel::Result<Value> {
    Ok(serde_json::to_value(crew::load(space_of(user), user).await?)?)
}

#[laravel::test(app = with_more_chats)]
async fn a_new_chat_has_its_own_messages_and_gets_a_title(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let fake = NanoAgent::fake()
        .reply("Hello.")
        .reply("Here’s one.")
        .reply("Yes.")
        .prevent_stray_prompts();
    write(&app, &user, &home(&nano), "My hat is red").await;
    settle_all().await?;

    let opened = post(&app, &user, &format!("{}/chats", home(&nano))).await;
    let chat = SideChat::query().first_or_fail().await?;
    opened.assert_redirect_to(path(&chat));
    let empty = app.get(path(&chat)).acting_as(&user).await.assert_inertia();
    empty.component("Nanos/Show");
    assert_eq!(empty.prop("nano.id"), Some(&json!(nano.id)));
    assert_eq!(empty.prop("chat.entries"), Some(&json!([])));
    assert_eq!(empty.prop("sideChat.title"), Some(&json!("")));

    write(
        &app,
        &user,
        &path(&chat),
        "**Write** a letter to the landlord about the broken window in the kitchen",
    )
    .await;
    settle_all().await?;
    write(&app, &user, &home(&nano), "Do you still know?").await;
    settle_all().await?;

    let here = there(&nano, &chat).await?;
    assert_eq!(
        said(&here, &user).await?.last().map(String::as_str),
        Some("Here’s one.")
    );
    assert_eq!(
        said(&nano, &user).await?,
        ["My hat is red", "Hello.", "Do you still know?", "Yes."]
    );
    assert_eq!(
        SideChat::find_or_fail(chat.id).await?.title,
        "Write a letter to the landlord about the broken…"
    );

    // Neither gets the words of the other, and only there it hears that there are others...
    let heard: Vec<String> = fake
        .recorded()
        .iter()
        .map(|prompt| prompt.messages.iter().map(|message| message.text()).collect::<String>())
        .collect();
    assert!(!heard[1].contains("My hat is red"));
    assert!(heard[2].contains("My hat is red") && !heard[2].contains("landlord"));
    let told = async |room: Room| {
        let run = at_work(&nano, &user, room).await?;
        let agent =
            NanoAgent::new(nano.clone(), Gate::new(&user), Browser::Offline).working_with(Team::of(&nano, &run).await?);

        Ok::<_, laravel::Error>(agent.instructions().contains("one of several with you"))
    };
    assert!(told(Room::side(chat.id)).await?);
    assert!(!told(Room::MAIN).await?);

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn an_empty_chat_is_opened_again_and_only_its_opener_gets_it(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let ben = User::factory().create().await?;
    join(&ben, nano.space_id).await?;
    let opens = format!("{}/chats", home(&nano));

    post(&app, &user, &opens).await.assert_redirect_to("/chats/1");
    post(&app, &user, &opens).await.assert_redirect_to("/chats/1");
    post(&app, &ben, &opens).await.assert_redirect_to("/chats/2");

    let mine = listed(&user).await?;
    assert_eq!(mine[0]["chats"].as_array().map(Vec::len), Some(1));
    assert_eq!(mine[0]["chats"][0]["used_at"], Value::Null);

    // Once it's used, the next one is new, and everyone sees who opened this one...
    chat(&nano, &user, "Letters").await?;
    post(&app, &user, &opens).await.assert_redirect_to("/chats/3");
    let members = crew::load(nano.space_id, &ben).await?;
    let theirs = serde_json::to_value(members)?;
    let titles: Vec<_> = theirs[0]["chats"].as_array().expect("chats").iter().collect();
    assert_eq!(titles.len(), 2);
    assert_eq!(titles[0]["is_own"], true);
    assert_eq!(
        (&titles[1]["title"], &titles[1]["opened_by"], &titles[1]["is_own"]),
        (&json!("Letters"), &json!(user.name), &json!(false))
    );

    Ok(())
}

/// A nano with one chat that looks back at nothing, for what it's like for everyone until #359.
#[laravel::test]
async fn nothing_is_there_until_it_is_switched_on(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _fake = NanoAgent::fake().reply("Hello.").prevent_stray_prompts();

    post(&app, &user, &format!("{}/chats", home(&nano)))
        .await
        .assert_not_found();
    assert_eq!(SideChat::query().count().await?, 0);

    write(&app, &user, &home(&nano), "Hi").await;
    settle_all().await?;
    let page = app.get(home(&nano)).acting_as(&user).await.assert_inertia();
    assert_eq!(page.prop("sideChat"), Some(&Value::Null));
    assert_eq!(page.prop("moreChats"), Some(&json!(false)));
    assert_eq!(page.prop("crew.0.chats"), Some(&json!([])));
    assert_eq!(said(&nano, &user).await?, ["Hi", "Hello."]);
    assert_eq!(work().await?, [(Room::MAIN, RunStatus::Completed)]);

    // Nor does the search know of one that's there from when it was on...
    let letters = chat(&nano, &user, "Letters").await?;
    db::table("agent_conversation_messages")
        .update(db::values! { conversation_id: letters.conversation_id.as_str() })
        .await?;
    let results = serde_json::to_value(search::search(&user, "hello", 0).await?)?;
    assert_eq!(results["found"], json!([]));

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn a_message_joins_only_the_work_of_its_own_chat(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let fake = NanoAgent::fake()
        .script([runs_ls(), Reply::text("Looked.")])
        .reply("Dear landlord.")
        .prevent_stray_prompts();

    write(&app, &user, &home(&nano), "Look around").await;
    until_it_runs(&sandbox, 1).await;
    write(&app, &user, &path(&letters), "Write to the landlord").await;
    write(&app, &user, &home(&nano), "And be quick").await;

    // They take turns, so the other chat waits...
    let side = Room::side(letters.id);
    assert_eq!(
        work().await?,
        [
            (Room::MAIN, RunStatus::Running),
            (side, RunStatus::Queued),
            (Room::MAIN, RunStatus::Queued)
        ]
    );
    sandbox.finish_command();
    settle_all().await?;

    assert_eq!(
        work().await?,
        [
            (Room::MAIN, RunStatus::Completed),
            (side, RunStatus::Completed),
            (Room::MAIN, RunStatus::Steered)
        ]
    );
    assert_eq!(said(&nano, &user).await?, ["Look around", "And be quick", "Looked."]);
    assert_eq!(
        said(&there(&nano, &letters).await?, &user).await?,
        ["Write to the landlord", "Dear landlord."]
    );
    assert_eq!(fake.recorded().len(), 2);

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn stop_ends_only_the_work_of_its_own_chat(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let side = Room::side(letters.id);
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([runs_ls(), Reply::text("Looked.")])
        .script([runs_ls(), Reply::text("Never said.")])
        .reply("Hello.")
        .prevent_stray_prompts();

    // What waits there goes, and what's going on here doesn't...
    write(&app, &user, &home(&nano), "Look around").await;
    until_it_runs(&sandbox, 1).await;
    write(&app, &user, &path(&letters), "Write to the landlord").await;
    post(&app, &user, &format!("{}/stop", path(&letters)))
        .await
        .assert_redirect();
    assert_eq!(
        work().await?,
        [(Room::MAIN, RunStatus::Running), (side, RunStatus::Stopped)]
    );
    sandbox.finish_command();
    settle_all().await?;
    assert_eq!(said(&nano, &user).await?, ["Look around", "Looked."]);

    // And the other way around...
    write(&app, &user, &path(&letters), "Once more").await;
    until_it_runs(&sandbox, 2).await;
    write(&app, &user, &home(&nano), "Hi").await;
    post(&app, &user, &format!("{}/stop", home(&nano)))
        .await
        .assert_redirect();
    let now = work().await?;
    assert_eq!(now[2], (side, RunStatus::Running));
    assert_eq!(now[3], (Room::MAIN, RunStatus::Stopped));
    post(&app, &user, &format!("{}/stop", path(&letters)))
        .await
        .assert_redirect();
    settle_all().await?;
    assert_eq!(work().await?[2], (side, RunStatus::Stopped));

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn a_queued_message_goes_in_its_own_chat(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([runs_ls(), Reply::text("Looked.")])
        .reply("One.")
        .prevent_stray_prompts();

    write(&app, &user, &home(&nano), "Look around").await;
    until_it_runs(&sandbox, 1).await;
    queue(&app, &user, &home(&nano), "For here").await;
    write(&app, &user, &path(&letters), "Write to the landlord").await;
    queue(&app, &user, &path(&letters), "For there").await;

    let texts = async |nano: &Nano| {
        let chat = shown(nano, &user).await?;
        let queue = chat["queue"]["messages"].as_array().cloned().unwrap_or_default();

        Ok::<_, laravel::Error>(queue.iter().map(|one| one["text"].clone()).collect::<Vec<_>>())
    };
    let here = there(&nano, &letters).await?;
    assert_eq!(texts(&nano).await?, ["For here"]);
    assert_eq!(texts(&here).await?, ["For there"]);

    // A stop holds only what waits in its chat...
    post(&app, &user, &format!("{}/stop", path(&letters)))
        .await
        .assert_redirect();
    sandbox.finish_command();
    settle_all().await?;
    assert_eq!(
        said(&nano, &user).await?,
        ["Look around", "Looked.", "For here", "One."]
    );
    assert_eq!(texts(&here).await?, ["For there"]);
    assert_eq!(QueuedMessage::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn an_answer_goes_on_in_the_chat_it_was_asked_in(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    update!(user {
        approval_mode: ApprovalMode::Ask
    })
    .await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let here = there(&nano, &letters).await?;
    let side = Room::side(letters.id);
    let sandbox = app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake()
        .script([runs_ls()])
        .script([runs_ls()])
        .reply("Looked there.")
        .prevent_stray_prompts();
    write(&app, &user, &path(&letters), "Look there").await;
    settle_all().await?;
    write(&app, &user, &home(&nano), "Look here").await;
    settle_all().await?;
    assert_eq!(
        work().await?,
        [(side, RunStatus::Waiting), (Room::MAIN, RunStatus::Waiting)]
    );

    // Each chat has its own card, also for the very same call, and the list of all says which one it's in...
    let cards = shown(&here, &user).await?["cards"].clone();
    assert_eq!(cards.as_array().map(Vec::len), Some(1));
    assert_eq!(shown(&nano, &user).await?["cards"].as_array().map(Vec::len), Some(1));
    let all = app.get("/approvals").acting_as(&user).await.assert_inertia();
    let places: Vec<_> = all
        .prop("approvals")
        .and_then(Value::as_array)
        .expect("approvals")
        .iter()
        .map(|approval| approval["place"].clone())
        .collect();
    assert!(places.contains(&Value::Null));
    assert!(places.contains(&json!({ "href": path(&letters), "name": "“Letters”" })));

    app.post(format!("{}/approvals", home(&nano)))
        .acting_as(&user)
        .json(json!({
            "message_id": cards[0]["message_id"],
            "calls": [cards[0]["questions"][0]["id"]],
            "approve": true,
            "always": false,
        }))
        .await
        .assert_redirect();
    settle_all().await?;

    assert_eq!(
        work().await?,
        [(side, RunStatus::Completed), (Room::MAIN, RunStatus::Waiting)]
    );
    assert_eq!(said(&here, &user).await?, ["Look there", "Looked there."]);
    assert_eq!(said(&nano, &user).await?, ["Look here"]);
    assert_eq!(sandbox.commands(), ["ls"]);

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn a_question_is_passed_over_only_in_its_own_chat(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let asks = Reply::call(
        "ask_question",
        json!({ "question": "Which one?", "options": [{ "label": "Red" }, { "label": "Blue" }] }),
    );
    let _fake = NanoAgent::fake()
        .script([asks, Reply::text("Tell me.")])
        .reply("Hello.")
        .reply("Red it is.")
        .prevent_stray_prompts();
    write(&app, &user, &path(&letters), "Paint the door").await;
    settle_all().await?;
    let question = Question::query().first_or_fail().await?;
    assert_eq!(question.room, Room::side(letters.id));

    // Writing elsewhere isn't an answer...
    write(&app, &user, &home(&nano), "Hi").await;
    settle_all().await?;
    assert_eq!(Question::find_or_fail(question.id).await?.status, QuestionStatus::Open);

    // A click is a message too, so the chat comes up again and doesn't fold away...
    let long_ago = laravel::now().timestamp() - SignedDuration::from_hours(24 * 30);
    update!(SideChat::query().filter(SideChat::id.eq(letters.id)) {
        used_at: Some(long_ago),
    })
    .await?;
    app.post(format!("/questions/{}/answer", question.id))
        .acting_as(&user)
        .header("X-Inertia", "true")
        .json(json!({ "option": 0 }))
        .await
        .assert_redirect();
    settle_all().await?;
    let here = there(&nano, &letters).await?;
    assert_eq!(said(&here, &user).await?.last().map(String::as_str), Some("Red it is."));
    assert_eq!(said(&nano, &user).await?, ["Hi", "Hello."]);
    let clicked_in = SideChat::find_or_fail(letters.id).await?;
    assert_eq!(clicked_in.title, "Letters");
    assert!(clicked_in.used_at.expect("when it was used") > long_ago);

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn what_is_done_beside_a_chat_leads_back_to_it(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let others = chat(&named(&user, "Scout").await?, &user, "Plans").await?;
    let words = json!([{ "kind": "text", "text": "Hello" }]);
    let blocks = serde_json::from_value(words).expect("blocks");
    let page = pages::make(&nano, &Sandbox::fake(), "Report", blocks, false).await?;
    let restore = async |body: Value| {
        app.post(format!("/pages/{}/versions", page.id))
            .acting_as(&user)
            .json(body)
            .await
    };

    restore(json!({ "revision": 1, "beside": true, "side_chat": letters.id }))
        .await
        .assert_redirect_to(format!("{}?artifact={}", path(&letters), page.id));
    // Another nano's chat is none of this one's...
    restore(json!({ "revision": 1, "beside": true, "side_chat": others.id }))
        .await
        .assert_redirect_to(format!("{}?artifact={}", home(&nano), page.id));

    app.put(format!("{}/model", home(&nano)))
        .acting_as(&user)
        .header("referer", path(&letters))
        .json(json!({ "connection_id": null, "model": null }))
        .await
        .assert_redirect_to(path(&letters));

    app.delete(format!("/pages/{}?side_chat={}", page.id, letters.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(path(&letters));

    Ok(())
}

/// Nearly every run is in no side chat. An index that has those too is taken for what groups ask, and reads them all.
#[laravel::test]
async fn no_index_has_what_is_in_no_side_chat(_app: Application) -> laravel::Result<()> {
    let indexes: Vec<(String, String)> =
        db::query!("SELECT name, sql FROM sqlite_master WHERE type = 'index' AND sql LIKE '%(side_chat_id)%'")
            .select_as()
            .await?;
    assert_eq!(indexes.len(), 10);

    for (name, sql) in indexes {
        assert!(sql.ends_with("WHERE side_chat_id IS NOT NULL"), "{name}: {sql}");
    }

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn a_finished_command_wakes_the_chat_that_waits_for_it(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let sandbox = app.swap(Sandbox::fake());
    sandbox.go_on(true);
    let builds = || {
        [
            Reply::call("run_command", json!({ "command": "make" })),
            Reply::call(
                "check_command",
                json!({ "command": "abcdefgh1234", "wake_me": "the build" }),
            ),
            Reply::text("I’ll tell you."),
        ]
    };
    let _fake = NanoAgent::fake()
        .script(builds())
        .reply("It’s built.")
        .prevent_stray_prompts();
    write(&app, &user, &path(&letters), "Build it").await;
    settle_all().await?;
    let waits = AwaitedCommand::query().first_or_fail().await?;
    assert_eq!(waits.side_chat_id, Some(letters.id));

    let person = Person::from(&user);
    assert!(awaited_commands::has_any(&nano, Room::side(letters.id), person).await?);
    assert!(!awaited_commands::has_any(&nano, Room::MAIN, person).await?);

    // Stop in the main chat isn't about it...
    runs::stop(&nano, Room::MAIN, &user).await?;
    settle_all().await?;
    assert_eq!(AwaitedCommand::query().count().await?, 1);

    sandbox.go_on(false);
    awaited_commands::follow().await?;
    settle_all().await?;
    let here = there(&nano, &letters).await?;
    assert_eq!(
        said(&here, &user).await?.last().map(String::as_str),
        Some("It’s built.")
    );
    assert_eq!(said(&nano, &user).await?, Vec::<String>::new());

    Ok(())
}

/// A run of this nano in a chat, as it is while it works.
async fn at_work(nano: &Nano, user: &User, room: Room) -> laravel::Result<Run> {
    create!(Run {
        nano: nano,
        room: room,
        user_id: user.id,
        trigger: Trigger::Message,
        status: RunStatus::Completed,
        prompt: "Do it",
        prompt_saved: true,
        chain: laravel::str::uuid7().to_string(),
        attempts: 1,
    })
    .await
}

#[laravel::test(app = with_more_chats)]
async fn commands_on_peoples_own_computers_and_coding_stay_with_their_chat(_app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let side = Room::side(letters.id);
    let person = Person::from(&user);
    let computer = create!(OwnComputer {
        user_id: user.id,
        name: "Laptop",
        public_key: "key",
        system: "macOS",
        runs_as: "ann",
        version: "0.1.0",
        asks: false,
        all_nanos: true,
    })
    .await?;

    for room in [Room::MAIN, side] {
        let run = at_work(&nano, &user, room).await?;
        create!(OwnCommand {
            user_id: user.id,
            own_computer_id: computer.id,
            nano_id: Some(nano.id),
            side_chat_id: room.in_side(),
            run_id: Some(run.id),
            chain: run.chain.as_str(),
            number: laravel::str::uuid7().to_string(),
            command: "make",
            state: OwnCommandState::Running,
            began_at: laravel::now().timestamp(),
        })
        .await?;
        create!(CodingSession {
            user_id: user.id,
            nano_id: Some(nano.id),
            side_chat_id: room.in_side(),
            what: if room == Room::MAIN { "the cart" } else { "the letter" },
            session: laravel::str::uuid7().to_string(),
            repository: "mara/shop",
            workplace: "Shop",
            command: Some("abcdefgh1234".to_owned()),
            mark: 1_u64,
            chain: run.chain.as_str(),
            asked_in: run.id,
            turns: 1_u32,
            began_at: laravel::now().timestamp(),
        })
        .await?;
    }

    for (nano, name) in [
        (nano.clone(), "the cart"),
        (there(&nano, &letters).await?, "the letter"),
    ] {
        let chat = shown(&nano, &user).await?;
        assert_eq!(chat["coding"].as_array().map(Vec::len), Some(1));
        assert_eq!(chat["coding"][0]["name"], name);
    }

    runs::stop(&nano, side, &user).await?;

    assert!(own_commands::has_any(&nano, Room::MAIN, person).await?);
    let left = CodingSession::query()
        .filter(CodingSession::ended_at.is_null())
        .pluck(CodingSession::what)
        .await?;
    assert!(left.contains(&"the cart".to_owned()), "{left:?}");
    assert!(!own_commands::has_any(&nano, side, person).await?);

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn a_subagent_reports_to_the_chat_that_sent_it(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let side = Room::side(letters.id);
    let fake = NanoAgent::fake()
        .script([
            Reply::call(
                "start_subagent",
                json!({ "name": "Research", "task": "Find the address" }),
            ),
            Reply::text("It’s on it."),
        ])
        .reply("Main Street 1.")
        .reply("They live at Main Street 1.")
        .prevent_stray_prompts();
    write(&app, &user, &path(&letters), "Where do they live?").await;
    settle_all().await?;

    assert_eq!(fake.recorded().len(), 3);
    assert!(work().await?.iter().all(|(room, _)| *room == side));
    let subagent = Subagent::query().first_or_fail().await?;
    assert_eq!(subagent.room, side);
    let here = there(&nano, &letters).await?;
    assert_eq!(
        said(&here, &user).await?.last().map(String::as_str),
        Some("They live at Main Street 1.")
    );
    assert_eq!(said(&nano, &user).await?, Vec::<String>::new());
    assert_eq!(shown(&nano, &user).await?["subagents"], json!([]));
    assert_eq!(
        shown(&here, &user).await?["subagents"].as_array().map(Vec::len),
        Some(1)
    );

    // It opens beside its own chat, and no other...
    let viewer = Person::from(&user);
    for (room, is_there) in [(side, true), (Room::MAIN, false)] {
        let found = subagents::open(subagent.id, &[nano.id], room, viewer).await?;
        assert_eq!(found.is_some(), is_there);
    }

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn what_another_nano_answers_comes_back_where_it_was_asked(app: Application) -> laravel::Result<()> {
    let (user, pip) = nano().await?;
    let scout = named(&user, "Scout").await?;
    let letters = chat(&pip, &user, "Letters").await?;
    let _fake = NanoAgent::fake()
        .script([
            Reply::call("ask_nano", json!({ "id": scout.id, "request": "Where is it?" })),
            Reply::text("I asked."),
        ])
        .reply("In the attic.")
        .reply("It’s in the attic.")
        .prevent_stray_prompts();
    write(&app, &user, &path(&letters), "Find my hat").await;
    settle_all().await?;

    let exchange = Exchange::query().first_or_fail().await?;
    assert_eq!(exchange.room, Room::side(letters.id));
    let here = there(&pip, &letters).await?;
    assert_eq!(
        said(&here, &user).await?.last().map(String::as_str),
        Some("It’s in the attic.")
    );
    assert_eq!(said(&pip, &user).await?, Vec::<String>::new());
    // The other one does it in its own main chat...
    assert_eq!(said(&scout, &user).await?, ["Where is it?", "In the attic."]);

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn stop_ends_only_what_its_chat_asked_another_nano(app: Application) -> laravel::Result<()> {
    let (user, pip) = nano().await?;
    let scout = named(&user, "Scout").await?;
    let letters = chat(&pip, &user, "Letters").await?;
    let side = Room::side(letters.id);
    let asks = || {
        [
            Reply::call("ask_nano", json!({ "id": scout.id, "request": "Look" })),
            Reply::text("I asked."),
        ]
    };
    let _fake = NanoAgent::fake()
        .script(asks())
        .script([runs_ls(), Reply::text("Looked.")])
        .reply("Scout looked.")
        .prevent_stray_prompts();
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    write(&app, &user, &path(&letters), "Have Scout look").await;
    until_it_runs(&sandbox, 1).await;

    let person = Person::from(&user);
    assert_eq!(delegation::open_for(&pip, side, person).await?.len(), 1);
    assert!(delegation::open_for(&pip, Room::MAIN, person).await?.is_empty());
    runs::stop(&pip, Room::MAIN, &user).await?;
    assert_eq!(delegation::open_for(&pip, side, person).await?.len(), 1);
    runs::stop(&pip, side, &user).await?;
    assert!(delegation::open_for(&pip, side, person).await?.is_empty());
    settle_all().await
}

#[laravel::test(app = with_more_chats)]
async fn each_chat_is_unread_by_itself(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let _fake = NanoAgent::fake()
        .reply("Dear landlord.")
        .reply("Hello.")
        .prevent_stray_prompts();
    let unread = async || {
        let crew = listed(&user).await?;

        Ok::<_, laravel::Error>((crew[0]["unread"].clone(), crew[0]["chats"][0]["unread"].clone()))
    };

    write(&app, &user, &path(&letters), "Write to the landlord").await;
    settle_all().await?;
    assert_eq!(unread().await?, (json!(false), json!(true)));
    post(&app, &user, &format!("{}/read", path(&letters)))
        .await
        .assert_successful();
    assert_eq!(unread().await?, (json!(false), json!(false)));

    write(&app, &user, &home(&nano), "Hi").await;
    settle_all().await?;
    assert_eq!(unread().await?, (json!(true), json!(false)));
    post(&app, &user, &format!("{}/read", home(&nano)))
        .await
        .assert_successful();
    assert_eq!(unread().await?, (json!(false), json!(false)));

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn a_nano_looks_back_at_the_chat_that_got_quiet(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-05-20T09:00:00Z".parse::<Timestamp>().expect("a time"));
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Noted.".to_owned());

    // Enough happened in one of them, and not in the other...
    write(&app, &user, &home(&nano), "Hi").await;
    settle_all().await?;
    for turn in 0..10 {
        write(&app, &user, &path(&letters), &format!("Write letter {turn}")).await;
        settle_all().await?;
    }
    app.travel(11.minutes());
    app.tick("look-back-at-chats").await?;
    settle_all().await?;

    let looked = Run::query().filter(Run::trigger.eq(Trigger::Learning)).get().await?;
    let rooms: Vec<_> = looked.iter().map(|run| run.room).collect();
    assert_eq!(rooms, [Room::side(letters.id)]);

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn what_it_writes_is_streamed_to_its_own_chat(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    // For as long as it takes to be sure that a draft goes out...
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([runs_ls(), Reply::text("Dear landlord.")])
        .prevent_stray_prompts();
    let mut feed = laravel::resolve::<Feed>().await?.subscribe();
    write(&app, &user, &path(&letters), "Write to the landlord").await;
    until_it_runs(&sandbox, 1).await;

    let mut writers = Vec::new();
    for _ in 0..3_000 {
        while let Ok(message) = feed.try_recv() {
            if let FeedEvent::Draft { writer, .. } = message.event {
                writers.push(serde_json::to_value(writer)?);
            }
        }
        if !writers.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    sandbox.finish_command();
    settle_all().await?;
    assert!(!writers.is_empty());
    for writer in writers {
        assert_eq!(
            writer,
            json!({
                "nano_id": nano.id,
                "group_id": null,
                "side_chat_id": letters.id,
                "subagent_id": null,
            })
        );
    }

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn whoever_cannot_open_a_nano_gets_to_none_of_its_chats(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let stranger = User::factory().create().await?;
    let ben = User::factory().create().await?;
    join(&ben, nano.space_id).await?;
    let here = path(&letters);

    for way in ["messages", "stop", "queue", "read", "readings"] {
        app.post(format!("{here}/{way}"))
            .acting_as(&stranger)
            .json(json!({ "message": "Hi" }))
            .await
            .assert_not_found();
    }
    for way in [here.clone(), format!("{here}/watch")] {
        app.get(way).acting_as(&stranger).await.assert_not_found();
    }
    app.patch(here.as_str())
        .acting_as(&stranger)
        .json(json!({ "title": "Mine" }))
        .await
        .assert_not_found();
    app.delete(here.as_str()).acting_as(&stranger).await.assert_not_found();
    post(&app, &stranger, &format!("{}/chats", home(&nano)))
        .await
        .assert_not_found();

    // Others in the space read it and rename it, but can't delete what isn't theirs...
    app.get(here.as_str()).acting_as(&ben).await.assert_ok();
    app.patch(here.as_str())
        .acting_as(&ben)
        .json(json!({ "title": " The window " }))
        .await
        .assert_redirect();
    app.delete(here.as_str()).acting_as(&ben).await.assert_forbidden();
    assert_eq!(SideChat::find_or_fail(letters.id).await?.title, "The window");

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn deleting_a_chat_leaves_the_others(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let taxes = chat(&nano, &user, "Taxes").await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .reply("Hello.")
        .reply("Taxes done.")
        .script([runs_ls(), Reply::text("Looked.")])
        .prevent_stray_prompts();
    write(&app, &user, &home(&nano), "Hi").await;
    settle_all().await?;
    write(&app, &user, &path(&taxes), "Do my taxes").await;
    settle_all().await?;
    write(&app, &user, &path(&letters), "Look around").await;
    until_it_runs(&sandbox, 1).await;

    // Not while it works there...
    app.delete(path(&letters)).acting_as(&user).await.assert_status(409);
    sandbox.finish_command();
    settle_all().await?;
    app.delete(path(&letters))
        .acting_as(&user)
        .await
        .assert_redirect_to(home(&nano));

    let left = SideChat::query().pluck(SideChat::id).await?;
    assert_eq!(left, [taxes.id]);
    assert!(work().await?.iter().all(|(room, _)| *room != Room::side(letters.id)));
    let conversation_id = letters.conversation_id.as_str();
    let words =
        db::query!("SELECT COUNT(*) FROM agent_conversation_messages WHERE conversation_id = {conversation_id}")
            .scalar::<i64>()
            .await?;
    assert_eq!(words, Some(0));
    assert_eq!(said(&nano, &user).await?, ["Hi", "Hello."]);
    assert_eq!(
        said(&there(&nano, &taxes).await?, &user).await?,
        ["Do my taxes", "Taxes done."]
    );

    // And there's no way to do it to the main one.
    app.delete(format!("/chats/{}", letters.id))
        .acting_as(&user)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn a_chat_stays_when_whoever_opened_it_leaves(_app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let ben = User::factory().create().await?;
    join(&ben, nano.space_id).await?;
    let letters = chat(&nano, &ben, "Letters").await?;
    side_chats::open(&nano, &ben).await?;
    assert_eq!(SideChat::query().count().await?, 2);

    let member = SpaceMember::query()
        .filter(SpaceMember::user_id.eq(ben.id) & SpaceMember::space_id.eq(nano.space_id))
        .first_or_fail()
        .await?;
    members::remove(&member, &user).await?;

    let left = SideChat::query().get().await?;
    assert_eq!(left.len(), 1);
    assert_eq!((left[0].id, left[0].user_id), (letters.id, None));

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn a_nano_that_goes_takes_all_its_chats_along(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let sandbox = app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake().reply("Dear landlord.").prevent_stray_prompts();
    write(&app, &user, &path(&letters), "Write to the landlord").await;
    settle_all().await?;

    // Archived, they can be read but not written in...
    nanos::archive(&nano, &sandbox).await?;
    app.get(path(&letters)).acting_as(&user).await.assert_ok();
    post(&app, &user, &format!("{}/chats", home(&nano)))
        .await
        .assert_status(409);

    nanos::retire(Nano::find_or_fail(nano.id).await?, &sandbox, false).await?;
    assert_eq!(SideChat::query().count().await?, 0);
    let words = db::query!("SELECT COUNT(*) FROM agent_conversation_messages")
        .scalar::<i64>()
        .await?;
    assert_eq!(words, Some(0));

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn a_manager_stops_what_a_nano_does_in_all_its_chats(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let boss = named(&user, "Mira").await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([runs_ls(), Reply::text("Never said.")])
        .script([
            Reply::call("stop_nano", json!({ "id": nano.id })),
            Reply::text("It stopped."),
        ])
        .prevent_stray_prompts();

    write(&app, &user, &path(&letters), "Write to the landlord").await;
    until_it_runs(&sandbox, 1).await;
    write(&app, &user, &home(&nano), "Look around").await;
    write(&app, &user, &home(&boss), "Stop Pip").await;
    settle_all().await?;

    assert_eq!(
        work().await?,
        [
            (Room::side(letters.id), RunStatus::Stopped),
            (Room::MAIN, RunStatus::Stopped),
            (Room::MAIN, RunStatus::Completed)
        ]
    );

    Ok(())
}

/// What the version before this change left: a main chat and a group, each with a subagent, something queued and work
/// that waits.
fn with_chats_from_before() -> Application {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("before-side-chats.sqlite");
    std::fs::File::create(&path).expect("an empty file");

    app::testing::configure_without_database()
        .with_env("DATABASE_URL", format!("sqlite:{}", path.display()))
        .with_env("MORE_CHATS", "true")
        .create()
}

#[laravel::test(app = with_chats_from_before)]
async fn chats_from_before_the_update_stay_as_they_are(app: Application) -> laravel::Result<()> {
    type Message = (u64, String, String, String, Option<String>);
    type Place = (u64, u64, Option<u64>, Option<u64>, String);
    let messages = async || {
        db::table("agent_conversation_messages")
            .select(("id", "conversation_id", "content", "payload", "meta"))
            .order_by("id")
            .get::<Message>()
            .await
    };
    let places = async || {
        db::table("runs")
            .select(("id", "nano_id", "group_id", "subagent_id", "status"))
            .order_by("id")
            .get::<Place>()
            .await
    };
    db::default_connection()?
        .schema()
        .without_foreign_key_constraints(async |tx| {
            tx.query(include_str!("fixtures/before-side-chats.sql"))
                .unprepared()
                .await
        })
        .await?;
    let (said_before, were_in) = (messages().await?, places().await?);
    assert!(said_before.len() > 20 && were_in.iter().any(|run| run.2.is_some() && run.3.is_some()));

    app.command("migrate --force").await.assert_successful();

    assert_eq!(messages().await?, said_before);
    assert_eq!(places().await?, were_in);
    assert_eq!(SideChat::query().count().await?, 0);
    let broken = db::query!("SELECT COUNT(*) FROM pragma_foreign_key_check")
        .scalar::<i64>()
        .await?;
    assert_eq!(broken, Some(0));
    for run in Run::query().get().await? {
        assert_eq!(run.room.in_side(), None);
    }

    // What they had open is still there, and only where it was...
    let ann = User::query()
        .with(User::memberships)
        .filter(User::name.eq("Ann"))
        .first_or_fail()
        .await?;
    let ben = User::query().filter(User::name.eq("Ben")).first_or_fail().await?;
    let pip = Nano::query().filter(Nano::name.eq("Pip")).first_or_fail().await?;
    let scout = Nano::query().filter(Nano::name.eq("Scout")).first_or_fail().await?;
    assert_eq!(listed(&ann).await?[0]["chats"], json!([]));
    let asked = shown(&scout, &ben).await?["entries"].clone();
    let asked = asked
        .as_array()
        .into_iter()
        .flatten()
        .find(|entry| !entry["question"].is_null());
    assert_eq!(
        asked.map(|entry| entry["question"]["status"].clone()),
        Some(json!("open"))
    );
    assert_eq!(shown(&scout, &ann).await?["queue"]["messages"][0]["text"], "Then this");
    assert_eq!(AwaitedCommand::query().first_or_fail().await?.side_chat_id, None);

    // And the nano goes on in the chat they know, with another one beside it...
    let _fake = NanoAgent::fake()
        .reply("Hello again.")
        .reply("A new one.")
        .prevent_stray_prompts();
    write(&app, &ann, &home(&pip), "Hi again").await;
    settle_all().await?;
    assert_eq!(said(&pip, &ann).await?.last().map(String::as_str), Some("Hello again."));
    let other = chat(&pip, &ann, "Another").await?;
    write(&app, &ann, &path(&other), "Hi there").await;
    settle_all().await?;
    assert_eq!(
        said(&there(&pip, &other).await?, &ann).await?,
        ["Hi there", "A new one."]
    );

    Ok(())
}

#[laravel::test(app = with_more_chats)]
async fn a_search_finds_what_was_said_in_each_chat_and_leads_there(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let (stranger, colleague) = (User::factory().create().await?, User::factory().create().await?);
    join(&colleague, nano.space_id).await?;
    let letters = chat(&nano, &user, "Letters").await?;
    let _fake = NanoAgent::fake()
        .reply("A plum here.")
        .reply("A plum there.")
        .prevent_stray_prompts();
    write(&app, &user, &home(&nano), "Name a fruit").await;
    settle_all().await?;
    write(&app, &user, &path(&letters), "And another").await;
    settle_all().await?;

    for person in [&user, &colleague] {
        let results = serde_json::to_value(search::search(person, "plum", 0).await?)?;
        let chats: Vec<_> = results["found"]
            .as_array()
            .expect("found")
            .iter()
            .map(|found| found["chat"].clone())
            .collect();
        assert_eq!(chats, [json!(path(&letters)), json!(home(&nano))]);
        let places = results["chats"].as_array().expect("chats");
        let named = |address: String| {
            let place = places.iter().find(|place| place["path"] == address).expect("its chat");

            (place["name"].clone(), place["with"].clone())
        };
        assert_eq!(named(path(&letters)), (json!("Letters"), json!("Pip")));
        assert_eq!(named(home(&nano)), (json!("Pip"), Value::Null));

        // Its address has the message, and no other chat does...
        let key = results["found"][0]["key"].as_str().expect("a key");
        let here = there(&nano, &letters).await?;
        assert!(replies::row_of(&here, key).await?.is_some());
        assert!(replies::row_of(&nano, key).await?.is_none());
        app.get(format!("{}?around={key}", path(&letters)))
            .acting_as(person)
            .await
            .assert_ok();
    }

    let nothing = serde_json::to_value(search::search(&stranger, "plum", 0).await?)?;
    assert_eq!(nothing["found"], json!([]));

    // And nothing once the chat is gone...
    app.delete(path(&letters)).acting_as(&user).await.assert_redirect();
    let left = serde_json::to_value(search::search(&user, "plum", 0).await?)?;
    assert_eq!(left["found"].as_array().map(Vec::len), Some(1));

    Ok(())
}
