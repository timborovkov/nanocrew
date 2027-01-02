//! What every way to reach a nano outside the app shares, without any of them.

use app::actions::messaging::answers::{self, Answer, Origin};
use app::actions::messaging::asked::{self, Part};
use app::actions::nanos::open_conversation;
use app::actions::questions;
use app::actions::runs;
use app::ai::NanoAgent;
use app::models::{MessageRequest, Nano, Room, Run, RunStatus, TelegramAccount, TelegramOutgoing, Trigger, User};
use app::services::sandbox::Sandbox;
use app::testing::{owner, settle};
use laravel::ai::{Agent, Reply};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;

async fn nano() -> laravel::Result<Nano> {
    let nano = Nano::factory().of(&User::factory().create().await?).create().await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

/// Send a nano a message from somewhere that isn't Telegram, and let it finish.
async fn write(nano: &Nano, text: &str) -> laravel::Result<Run> {
    let work = runs::Work::new(Room::MAIN, owner(nano).await?, Trigger::Message, text);
    let run = db::transaction(async |_tx| {
        let run = runs::save(nano, &work, &[]).await?;
        create!(MessageRequest { run_id: run.id }).await?;

        Ok(run)
    })
    .await?;
    runs::start(nano).await?;
    settle(nano).await?;

    Run::find_or_fail(run.id).await
}

/// The messages without an answer that came from somewhere else than Telegram.
async fn from_elsewhere() -> laravel::Result<Vec<MessageRequest>> {
    MessageRequest::query()
        .filter(MessageRequest::answered.eq(false))
        .filter(MessageRequest::telegram_account_id.is_null())
        .get()
        .await
}

async fn answer(run: &Run, nano: &Nano) -> laravel::Result<Option<Answer>> {
    let requests = from_elsewhere().await?;

    db::transaction(async |_tx| answers::answer(run, nano, requests, run.status, Some("A note.")).await).await
}

/// Link the Telegram account of a nano's owner.
async fn in_telegram(nano: &Nano) -> laravel::Result<TelegramAccount> {
    create!(TelegramAccount {
        user_id: nano.creator_id,
        telegram_id: 7_000 + i64::try_from(nano.id)?,
        name: "@ada_l",
        nano_id: Some(nano.id),
        notices: true,
    })
    .await
}

fn ids(requests: &[MessageRequest]) -> Vec<u64> {
    requests.iter().map(|request| request.id).collect()
}

/// What goes out in Telegram, the oldest first.
async fn sent() -> laravel::Result<Vec<String>> {
    let queued = TelegramOutgoing::query()
        .order_by(TelegramOutgoing::id.asc())
        .get()
        .await?;
    let texts = queued.iter().map(|sent| {
        let body: Value = serde_json::from_str(&sent.body).expect("JSON");

        body["text"].as_str().unwrap_or_default().to_owned()
    });

    Ok(texts.collect())
}

#[laravel::test]
async fn one_run_answers_every_place_it_was_asked_from(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());

    for telegram_came_first in [true, false] {
        TelegramOutgoing::query().delete().await?;
        let _model = NanoAgent::fake()
            .script([Reply::call("run_command", json!({ "command": "ls" }))])
            .reply("Here you go.")
            .prevent_stray_prompts();
        let nano = nano().await?;
        let account = in_telegram(&nano).await?;
        let person = owner(&nano).await?;

        // The second message joins the work on the first...
        let [first, second] = db::transaction(async |_tx| {
            let first = runs::save(
                &nano,
                &runs::Work::new(Room::MAIN, person, Trigger::Message, "Look"),
                &[],
            )
            .await?;
            let second = runs::save(
                &nano,
                &runs::Work::new(Room::MAIN, person, Trigger::Message, "Here too"),
                &[],
            )
            .await?;

            for (run, is_telegrams) in [(&first, telegram_came_first), (&second, !telegram_came_first)] {
                create!(MessageRequest {
                    run_id: run.id,
                    telegram_account_id: is_telegrams.then_some(account.id),
                })
                .await?;
            }

            Ok([first, second])
        })
        .await?;
        let elsewhere = ids(&from_elsewhere().await?);
        runs::start(&nano).await?;
        settle(&nano).await?;

        // Telegram got its question, and that takes nothing from the other...
        let run = Run::find_or_fail(first.id).await?;
        assert_eq!(run.status, RunStatus::Waiting);
        assert_eq!(Run::find_or_fail(second.id).await?.joined, Some(first.id));
        let asked = sent().await?;
        assert_eq!(asked.len(), 1);
        assert!(asked[0].contains("needs your answer"));
        let requests = from_elsewhere().await?;
        let so_far = db::transaction(async |_tx| answers::said_so_far(&run, &nano, requests).await)
            .await?
            .expect("it waits too");
        assert_eq!(ids(&so_far.requests), elsewhere);

        let calls: Vec<_> = asked::questions(&run, &nano)
            .await?
            .into_iter()
            .map(|asked| asked.id)
            .collect();
        let step = run.waits_in.expect("a step");
        assert!(runs::answer(&nano, person, step, &calls, runs::Answer::Once).await?);
        settle(&nano).await?;

        // The same goes for the answer...
        let run = Run::find_or_fail(run.id).await?;
        assert_eq!(run.status, RunStatus::Completed);
        assert_eq!(sent().await?.last().map(String::as_str), Some("Here you go."));
        assert!(answers::unanswered(Origin::Telegram(account.id)).await?.is_empty());
        assert_eq!(ids(&from_elsewhere().await?), elsewhere);
        let given = answer(&run, &nano).await?.expect("an answer");
        assert_eq!(ids(&given.requests), elsewhere);
        assert_eq!(given.said.len(), 1);
        assert_eq!(given.said[0].content, "Here you go.");
        assert!(from_elsewhere().await?.is_empty());
    }

    Ok(())
}

#[laravel::test]
async fn an_answer_is_given_once_and_telegram_leaves_it_alone(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let _model = NanoAgent::fake()
        .script([
            Reply::call("offer_app", json!({ "app": "linear" })),
            Reply::text("Here you go."),
        ])
        .prevent_stray_prompts();
    let nano = nano().await?;
    // The same person also has Telegram, but this didn't come from there...
    in_telegram(&nano).await?;

    let run = write(&nano, "Hello").await?;
    assert_eq!(run.status, RunStatus::Completed);
    assert_eq!(TelegramOutgoing::query().count().await?, 0);
    let waiting = from_elsewhere().await?;
    assert_eq!(waiting.len(), 1);

    let given = answer(&run, &nano).await?.expect("an answer");
    let said: Vec<_> = given.said.iter().map(|said| said.content.as_str()).collect();
    assert_eq!(said, ["Here you go."]);
    let apps: Vec<_> = given.made.apps.iter().map(|app| app.id()).collect();
    assert_eq!(apps, ["linear"]);
    assert_eq!(given.error.as_deref(), Some("A note."));
    assert_eq!(ids(&given.requests), ids(&waiting));

    assert!(from_elsewhere().await?.is_empty());
    assert!(answer(&run, &nano).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn a_question_goes_along_as_text_to_answer_by_writing(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let question = json!({
        "question": "Which co\u{202e}lour?",
        "options": [{ "label": "Red", "explanation": "Like the logo" }, { "label": "Blue" }],
    });
    let _model = NanoAgent::fake()
        .script([Reply::call("ask_question", question), Reply::text("Tell me.")])
        .prevent_stray_prompts();
    let nano = nano().await?;
    in_telegram(&nano).await?;

    let run = write(&nano, "Paint the door").await?;
    let given = answer(&run, &nano).await?.expect("an answer");
    let asked: Vec<_> = given.made.questions.iter().map(questions::in_words).collect();

    assert_eq!(
        asked,
        ["Which co⟨U+202E⟩lour?\n1. Red: Like the logo\n2. Blue\n\nAnswer with a number, or in your own words."]
    );

    Ok(())
}

#[laravel::test]
async fn what_a_run_asks_can_be_shown_anywhere(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let _model = NanoAgent::fake()
        .script([Reply::call("run_command", json!({ "command": "echo a\u{202e}b" }))])
        .prevent_stray_prompts();
    let nano = nano().await?;

    let run = write(&nano, "Say it").await?;
    assert_eq!(run.status, RunStatus::Waiting);
    let questions = asked::questions(&run, &nano).await?;
    let parts = asked::describe(&run, &nano, &questions).await?;

    assert!(matches!(&parts[0], Part::Bold(text) if *text == format!("{} needs your answer", nano.name)));
    let blocks: Vec<_> = parts
        .iter()
        .filter_map(|part| match part {
            Part::Block(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(blocks.len(), 1);
    assert!(
        blocks[0].contains("U+202E") && !blocks[0].contains('\u{202e}'),
        "{blocks:?}"
    );

    // Whoever wrote is told about it, and nothing else is new to them...
    let requests = from_elsewhere().await?;
    let said = answers::said_so_far(&run, &nano, requests).await?;
    assert!(said.is_some_and(|so_far| so_far.said.is_empty()));

    // A stop ends that work, and it's an answer without words.
    runs::stop(&nano, Room::MAIN, owner(&nano).await?).await?;
    let run = Run::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::Stopped);
    let given = answer(&run, &nano).await?.expect("an answer");
    assert!(given.said.is_empty() && given.error.is_none());
    assert!(from_elsewhere().await?.is_empty());
    assert!(sandbox.commands().is_empty());

    Ok(())
}
