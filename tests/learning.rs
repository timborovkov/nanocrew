//! How a nano looks back at a quiet chat and learns from it.

use std::time::Duration;

use app::actions::approvals::Gate;
use app::actions::nanos::open_conversation;
use app::actions::{chats, crew, history, learning, memories, message_queue, nano_choices, runs, skills, spending};
use app::ai::NanoAgent;
use app::models::{ApprovalMode, ChatId, Nano, PushMessage, Run, RunStatus, Trigger, User};
use app::services::runner::Runner;
use app::services::sandbox::Browser;
use app::testing::owner;
use laravel::ai::{Agent, Reply};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

const MORNING: &str = "2027-01-08T08:00:00Z";
const NOTHING: &str = "NO_RESPONSE";
const STEPS: &str = "1. Read the numbers.\n2. Write three short bullets, never a table.";
const LEARNED: &str = "I'll keep your reports to three bullets from now on.";

async fn settle(nano: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..6_000 {
        if !runner.is_active(nano.id) {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano never finished");
}

async fn talk(nano: &Nano, turns: usize) -> laravel::Result<()> {
    for turn in 0..turns {
        let _fake = NanoAgent::fake().reply("Here it is.").prevent_stray_prompts();
        let message = format!("Report {turn}, and no tables please");
        runs::enqueue(nano, owner(nano).await?, Trigger::Message, &message).await?;
        settle(nano).await?;
    }

    Ok(())
}

/// A nano whose owner had this many turns with it.
async fn after(app: &Application, turns: usize) -> laravel::Result<(User, Nano)> {
    app.travel_to(MORNING.parse::<Timestamp>().expect("a time"));

    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&nano).await?;
    talk(&nano, turns).await?;

    Ok((user, nano))
}

async fn tick(app: &Application, nano: &Nano) -> laravel::Result<()> {
    app.tick("look-back-at-chats").await?;

    settle(nano).await
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
}

async fn looks(nano: &Nano) -> laravel::Result<Vec<Run>> {
    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::trigger.eq(Trigger::Learning))
        .order_by(Run::id.asc())
        .get()
        .await
}

fn save_skill() -> Reply {
    Reply::call(
        "save_skill",
        json!({ "name": "report", "description": "For every report.", "steps": STEPS }),
    )
}

#[laravel::test]
async fn it_keeps_what_its_owner_corrected(app: Application) -> laravel::Result<()> {
    let (user, nano) = after(&app, 10).await?;
    let model = NanoAgent::fake()
        .script([
            save_skill(),
            Reply::call("remember", json!({ "fact": "Dislikes tables." })),
            Reply::text(LEARNED),
        ])
        .prevent_stray_prompts();

    tick(&app, &nano).await?;
    assert!(looks(&nano).await?.is_empty(), "the chat isn't quiet yet");

    app.travel(11.minutes());
    tick(&app, &nano).await?;

    let look = looks(&nano).await?.pop().expect("a look back");
    assert_eq!((look.status, look.quiet), (RunStatus::Completed, false));
    let saved = skills::usable(&nano, &user).await?.pop().expect("a skill");
    assert_eq!((saved.name.as_str(), saved.steps.as_str()), ("report", STEPS));
    assert!(!saved.all_nanos);
    assert_eq!(memories::own(&nano).await?[0].text, "Dislikes tables.");

    // Its owner reads what it learned, and not what it was told...
    let chat = chat(&nano).await?;
    let entries = chat["entries"].as_array().expect("entries");
    let shown: Vec<_> = entries[20..]
        .iter()
        .map(|entry| entry["tool"].as_str().or(entry["text"].as_str()).unwrap_or_default())
        .collect();
    assert_eq!(shown, ["save_skill", "remember", LEARNED]);
    let crew = serde_json::to_value(crew::load(nano.space_id, &user).await?)?.to_string();
    assert!(crew.contains(LEARNED), "{crew}");
    assert_eq!(PushMessage::query().count().await?, 0);

    model.assert_prompted(|prompt| prompt.text.contains("The chat has gone quiet"));

    // Once is enough...
    app.travel(11.minutes());
    tick(&app, &nano).await?;
    assert_eq!(looks(&nano).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn nobody_hears_when_there_was_nothing_to_learn(app: Application) -> laravel::Result<()> {
    let (user, nano) = after(&app, 10).await?;
    let before = chat(&nano).await?["entries"].clone();
    let fake = NanoAgent::fake()
        .script([
            Reply::call("search_chat", json!({ "words": "tables" })),
            Reply::text(NOTHING),
        ])
        .prevent_stray_prompts();

    app.travel(11.minutes());
    tick(&app, &nano).await?;
    drop(fake);

    assert!(looks(&nano).await?[0].quiet);
    assert_eq!(chat(&nano).await?["entries"], before);
    let crew = serde_json::to_value(crew::load(nano.space_id, &user).await?)?.to_string();
    assert!(crew.contains("Here it is."), "{crew}");

    // The nano doesn't see it either...
    let fake = NanoAgent::fake().reply("Hello!").prevent_stray_prompts();
    runs::enqueue(&nano, &user, Trigger::Message, "Hi").await?;
    settle(&nano).await?;
    drop(fake);
    let run = Run::query().order_by(Run::id.desc()).first_or_fail().await?;
    let seen = history::before(&nano, &run)
        .await?
        .expect("what came before")
        .before(&[]);
    let seen = serde_json::to_string(&seen)?;
    assert!(
        seen.contains("Report 9") && !seen.contains("The chat has gone quiet"),
        "{seen}"
    );

    Ok(())
}

#[laravel::test]
async fn a_look_back_that_fails_bothers_nobody(app: Application) -> laravel::Result<()> {
    let (_, nano) = after(&app, 10).await?;
    // Without anything to say, the model breaks...
    let _fake = NanoAgent::fake().prevent_stray_prompts();

    app.travel(11.minutes());
    tick(&app, &nano).await?;

    let look = &looks(&nano).await?[0];
    assert_eq!((look.status, look.quiet), (RunStatus::Failed, true));
    let chat = chat(&nano).await?;
    assert_eq!(chat["error"], Value::Null);
    assert_eq!(chat["entries"].as_array().map(Vec::len), Some(20));

    Ok(())
}

#[laravel::test]
async fn it_only_looks_when_enough_happened_lately(app: Application) -> laravel::Result<()> {
    let (_, nano) = after(&app, 9).await?;
    let _fake = NanoAgent::fake().reply(NOTHING).prevent_stray_prompts();

    app.travel(11.minutes());
    tick(&app, &nano).await?;
    assert!(looks(&nano).await?.is_empty());

    talk(&nano, 1).await?;
    app.travel(2.days());
    tick(&app, &nano).await?;
    assert!(looks(&nano).await?.is_empty(), "that was too long ago");

    Ok(())
}

#[laravel::test]
async fn its_person_can_turn_it_off(app: Application) -> laravel::Result<()> {
    let (user, nano) = after(&app, 10).await?;
    app.put("/settings/learning")
        .acting_as(&user)
        .json(json!({ "learn": false }))
        .await
        .assert_redirect();

    app.travel(11.minutes());
    tick(&app, &nano).await?;
    assert!(looks(&nano).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn it_waits_while_its_person_paused_their_nanos(app: Application) -> laravel::Result<()> {
    let (mut user, nano) = after(&app, 10).await?;
    update!(user {
        nanos_paused_at: Some(laravel::now())
    })
    .await?;
    assert!(spending::hold_on(&nano, &user).await?.is_some());

    app.travel(11.minutes());
    tick(&app, &nano).await?;
    assert!(looks(&nano).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn it_reaches_nothing_but_its_own_notes(app: Application) -> laravel::Result<()> {
    let (user, nano) = after(&app, 10).await?;
    memories::save(nano.space_id, None, &user, "The office is in Bergen.").await?;
    let _model = NanoAgent::fake()
        .script([
            Reply::call("remember", json!({ "fact": "Dislikes tables.", "shared": true })),
            Reply::call("correct_memory", json!({ "id": 1, "fact": "The office is in Oslo." })),
            Reply::call(
                "save_skill",
                json!({ "name": "report", "description": "For reports.", "steps": STEPS, "shared": true }),
            ),
            Reply::text(NOTHING),
        ])
        .prevent_stray_prompts();

    app.travel(11.minutes());
    tick(&app, &nano).await?;

    assert!(looks(&nano).await?[0].quiet);
    assert!(memories::own(&nano).await?.is_empty());
    let shared = memories::shared(nano.space_id).await?;
    assert_eq!(shared.len(), 1);
    assert_eq!(shared[0].text, "The office is in Bergen.");
    assert!(skills::usable(&nano, &user).await?.is_empty());

    let agent = NanoAgent::new(nano.clone(), Gate::of(&looks(&nano).await?[0]), Browser::Ready).looking_back(true);
    let mut tools: Vec<_> = agent
        .tools()
        .as_slice()
        .iter()
        .map(|tool| tool.name().to_owned())
        .collect();
    tools.sort_unstable();
    assert_eq!(
        tools,
        [
            "change_skill",
            "correct_memory",
            "read_chat",
            "read_result",
            "recall_memory",
            "remember",
            "save_skill",
            "search_chat",
            "use_skill",
        ]
    );

    Ok(())
}

#[laravel::test]
async fn what_strangers_said_still_needs_a_yes(app: Application) -> laravel::Result<()> {
    let (mut user, nano) = after(&app, 9).await?;
    update!(user {
        approval_mode: ApprovalMode::Ask
    })
    .await?;
    nano_choices::set_mode(&nano, &user, Some(ApprovalMode::Ask)).await?;
    let fake = NanoAgent::fake().reply("Read it.").prevent_stray_prompts();
    runs::enqueue_carrying(&nano, &user, Trigger::Message, "Read this", true).await?;
    settle(&nano).await?;
    drop(fake);
    let _fake = NanoAgent::fake()
        .script([save_skill()])
        .script([Reply::text(LEARNED)])
        .prevent_stray_prompts();

    app.travel(11.minutes());
    tick(&app, &nano).await?;

    let look = looks(&nano).await?.pop().expect("a look back");
    assert_eq!(look.status, RunStatus::Waiting);
    assert_eq!(chat(&nano).await?["cards"].as_array().map(Vec::len), Some(1));
    assert_eq!(PushMessage::query().count().await?, 0);
    assert!(!message_queue::has_any(ChatId::Nano(nano.id), (&user).into()).await?);

    // It stays there, however much else goes on...
    learning::make_way(nano.clone()).await?;
    assert_eq!(looks(&nano).await?[0].status, RunStatus::Waiting);

    let cards = &chat(&nano).await?["cards"];
    let calls = [cards[0]["questions"][0]["id"].as_str().expect("a call").to_owned()];
    runs::answer(&nano, &user, look.waits_in.expect("a message"), &calls, true).await?;
    settle(&nano).await?;
    assert_eq!(skills::usable(&nano, &user).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_message_never_waits_for_it(app: Application) -> laravel::Result<()> {
    let (user, nano) = after(&app, 10).await?;
    let _fake = NanoAgent::fake().reply("On it.").prevent_stray_prompts();
    // Something holds the nano, so what's queued stays there...
    let held = laravel::resolve::<Runner>()
        .await?
        .reserve_nano(nano.id)
        .expect("nothing else is going on");

    app.travel(11.minutes());
    app.tick("look-back-at-chats").await?;
    assert_eq!(looks(&nano).await?[0].status, RunStatus::Queued);

    runs::enqueue(&nano, &user, Trigger::Message, "One more thing").await?;
    assert_eq!(looks(&nano).await?[0].status, RunStatus::Stopped);
    drop(held);
    runs::start(&nano).await?;
    settle(&nano).await?;

    let entries = chat(&nano).await?["entries"].clone();
    assert_eq!(entries[21]["text"], "On it.");

    // It gets another try, once the chat is quiet again...
    let _fake = NanoAgent::fake().reply(NOTHING).prevent_stray_prompts();
    app.travel(11.minutes());
    tick(&app, &nano).await?;
    assert_eq!(looks(&nano).await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn one_that_was_cut_off_only_comes_back_after_something_new(app: Application) -> laravel::Result<()> {
    let (_, nano) = after(&app, 10).await?;
    let held = laravel::resolve::<Runner>()
        .await?
        .reserve_nano(nano.id)
        .expect("a nano");
    app.travel(11.minutes());
    app.tick("look-back-at-chats").await?;
    let mut look = looks(&nano).await?.pop().expect("a look back");
    update!(look {
        status: RunStatus::Running
    })
    .await?;
    drop(held);

    // As if the server had restarted...
    laravel::resolve::<Runner>().await?.recover().await?;
    settle(&nano).await?;
    assert_eq!(looks(&nano).await?[0].status, RunStatus::Stopped);

    app.travel(11.minutes());
    tick(&app, &nano).await?;
    assert_eq!(looks(&nano).await?.len(), 1);

    let fake = NanoAgent::fake().reply("Sure.").prevent_stray_prompts();
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "And again").await?;
    settle(&nano).await?;
    drop(fake);
    let _fake = NanoAgent::fake().reply(NOTHING).prevent_stray_prompts();
    app.travel(11.minutes());
    tick(&app, &nano).await?;
    assert_eq!(looks(&nano).await?.len(), 2);

    Ok(())
}
