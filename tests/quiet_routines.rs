//! Runs of routines that had nothing to report.

use app::actions::history::recent_runs;
use app::actions::nanos::open_conversation;
use app::actions::{chats, crew, routine_cards, routine_runs, routines};
use app::ai::NanoAgent;
use app::models::{Nano, PushMessage, Question, QuestionStatus, Routine, Run, TelegramAccount, TelegramOutgoing, User};
use app::testing::{owner, settle, settle_all};
use laravel::ai::{Agent, Reply};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

const MORNING: &str = "2027-01-08T08:00:00Z";
const NOTHING: &str = "NO_RESPONSE";

/// A nano that looks for something every hour, and an owner who hears everything on their phone.
async fn watching(app: &Application) -> laravel::Result<(User, Nano, Routine)> {
    app.travel_to(MORNING.parse::<Timestamp>().expect("a time"));

    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&nano).await?;

    app.post(format!("/nanos/{}/routines", nano.id))
        .acting_as(&user)
        .json(json!({
            "name": "Rain watch",
            "instruction": "Tell me when it will rain.",
            "when": { "kind": "hourly", "minute": 0 },
            "to_telegram": true,
        }))
        .await
        .assert_redirect();
    let routine = routines::of(nano.id).await?.pop().expect("a routine");

    app.post("/settings/notifications/devices")
        .acting_as(&user)
        .json(json!({
            "endpoint": "https://push.test/send/abc",
            "key": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
            "auth": "BTBZMqHH6r4Tts7J_aSIgg",
            "device": "Firefox on Linux",
        }))
        .await
        .assert_redirect();
    create!(TelegramAccount {
        user_id: user.id,
        telegram_id: 7001_i64,
        name: "@ada_l",
        nano_id: Some(nano.id),
        notices: true,
    })
    .await?;

    Ok((user, nano, routine))
}

async fn an_hour_later(app: &Application, nano: &Nano) -> laravel::Result<()> {
    app.travel(1.hours());
    app.tick("start-due-routines").await?;

    settle(nano).await
}

async fn heard() -> laravel::Result<(u64, u64)> {
    Ok((
        PushMessage::query().count().await?,
        TelegramOutgoing::query().count().await?,
    ))
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
}

#[laravel::test]
async fn a_routine_with_nothing_to_report_disturbs_nobody(app: Application) -> laravel::Result<()> {
    let (user, nano, routine) = watching(&app).await?;
    let _model = NanoAgent::fake()
        .reply("Rain at noon.")
        .reply(NOTHING)
        .reply(NOTHING)
        .reply(NOTHING)
        .reply(NOTHING)
        .prevent_stray_prompts();

    an_hour_later(&app, &nano).await?;
    assert_eq!(heard().await?, (1, 1));

    // More of them than a chat shows of one routine...
    for _ in 0..4 {
        an_hour_later(&app, &nano).await?;
    }

    assert_eq!(heard().await?, (1, 1));

    let chat = chat(&nano).await?;
    let entries = chat["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 3, "{entries:#?}");
    assert_eq!(entries[1]["text"], "Rain at noon.");
    assert_eq!(
        (&entries[2]["kind"], &entries[2]["runs"]),
        (&json!("hidden"), &json!(4))
    );

    // The nano still sees what it told its owner, and so does the list of nanos...
    let seen = recent_runs(&nano).await?;
    assert_eq!(seen.len(), 1);
    let crew = serde_json::to_value(crew::load(nano.space_id, &user).await?)?;
    assert!(crew.to_string().contains("Rain at noon."), "{crew}");

    let cards = serde_json::to_value(routine_cards::load(&nano, owner(&nano).await?).await?)?;
    let runs = cards[0]["runs"].as_array().expect("runs");
    assert_eq!(runs.len(), 5);
    assert_eq!((&runs[0]["quiet"], &runs[0]["result"]), (&json!(true), &json!("")));
    assert_eq!(
        (&runs[4]["quiet"], &runs[4]["result"]),
        (&json!(false), &json!("Rain at noon."))
    );
    assert!(Routine::find_or_fail(routine.id).await?.active);

    Ok(())
}

#[laravel::test]
async fn only_a_run_nobody_asked_for_may_stay_quiet(app: Application) -> laravel::Result<()> {
    let (_, nano, routine) = watching(&app).await?;
    let _model = NanoAgent::fake()
        .reply("Dry all day.")
        .reply("Dry.")
        .prevent_stray_prompts();

    routine_runs::start(&routine).await?;
    settle(&nano).await?;
    an_hour_later(&app, &nano).await?;

    let runs = Run::query().order_by(Run::id.asc()).get().await?;
    let mut told = Vec::new();

    for run in &runs {
        told.push(routine_runs::told(run).await?.expect("a message").contains(NOTHING));
    }

    assert_eq!(told, [false, true]);

    Ok(())
}

#[laravel::test]
async fn what_a_run_made_is_never_kept_quiet(app: Application) -> laravel::Result<()> {
    let (_, nano, _) = watching(&app).await?;
    let _model = NanoAgent::fake()
        .script([
            Reply::call(
                "make_page",
                json!({ "title": "Rain", "blocks": [{ "kind": "text", "text": "Wet" }] }),
            ),
            Reply::text(NOTHING),
        ])
        .prevent_stray_prompts();

    an_hour_later(&app, &nano).await?;

    assert_eq!(heard().await?.0, 1);
    let chat = chat(&nano).await?;
    let entries = chat["entries"].as_array().expect("entries");
    assert!(entries.iter().any(|entry| entry["tool"] == "make_page"), "{entries:#?}");
    assert!(!chat["entries"].to_string().contains(NOTHING));

    Ok(())
}

#[laravel::test]
async fn a_question_of_a_routine_reaches_its_owner(app: Application) -> laravel::Result<()> {
    let (user, nano, _) = watching(&app).await?;
    let question = json!({ "question": "Close the roof?", "options": [{ "label": "Yes" }, { "label": "No" }] });
    let _model = NanoAgent::fake()
        .script([Reply::call("ask_question", question), Reply::text(NOTHING)])
        .reply(NOTHING)
        .prevent_stray_prompts();

    an_hour_later(&app, &nano).await?;
    // On Telegram, that's what it's about and then the question...
    assert_eq!(heard().await?, (1, 2));
    assert!(!Run::query().first_or_fail().await?.quiet);

    // Nobody has to be there. It's still open long after...
    an_hour_later(&app, &nano).await?;
    app.travel(30.days());
    let asked = Question::query().first_or_fail().await?;
    assert_eq!((asked.user_id, asked.status), (user.id, QuestionStatus::Open));
    assert_eq!(heard().await?, (1, 2));

    Ok(())
}

/// What reaches a phone and Telegram when a routine asked something, and what its subagent did ended the work with this.
async fn told_after_a_question(app: &Application, last: &str) -> laravel::Result<(u64, String)> {
    let (_, nano, _) = watching(app).await?;
    let start = json!({ "name": "Look", "task": "Look at the sky" });
    let question = json!({ "question": "Close the roof?", "options": [{ "label": "Yes" }, { "label": "No" }] });
    let _model = NanoAgent::fake()
        .script([
            Reply::call("start_subagent", start),
            Reply::call("ask_question", question),
            Reply::text("Someone looks."),
        ])
        .reply("Not a cloud.")
        .reply(last)
        .prevent_stray_prompts();

    an_hour_later(app, &nano).await?;
    settle_all().await?;

    let sent = TelegramOutgoing::query().pluck(TelegramOutgoing::body).await?;

    Ok((PushMessage::query().count().await?, sent.join("\n")))
}

#[laravel::test]
async fn a_question_is_told_when_a_later_run_has_nothing_to_report(app: Application) -> laravel::Result<()> {
    let (on_phone, sent) = told_after_a_question(&app, NOTHING).await?;

    assert_eq!(on_phone, 1);
    assert_eq!(sent.matches("Close the roof?").count(), 1, "{sent}");
    assert!(!sent.contains(NOTHING), "{sent}");

    Ok(())
}

#[laravel::test]
async fn a_question_goes_along_with_what_a_later_run_reports(app: Application) -> laravel::Result<()> {
    let (on_phone, sent) = told_after_a_question(&app, "It stays dry.").await?;

    assert_eq!(on_phone, 1);
    assert_eq!(sent.matches("Close the roof?").count(), 1, "{sent}");
    assert!(sent.contains("It stays dry.") && sent.contains("1. Yes"), "{sent}");

    Ok(())
}

#[laravel::test]
async fn a_failed_run_is_never_kept_quiet(app: Application) -> laravel::Result<()> {
    let (_, nano, _) = watching(&app).await?;
    // Without anything to say, the model breaks...
    let _model = NanoAgent::fake().prevent_stray_prompts();

    an_hour_later(&app, &nano).await?;

    assert_eq!(heard().await?.0, 1);
    assert!(!Run::query().first_or_fail().await?.quiet);

    Ok(())
}
