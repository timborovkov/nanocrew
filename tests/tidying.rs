//! How what a nano remembers is tidied at night, and how it comes back.

use std::sync::{Arc, Mutex};

use app::actions::memories::{self, Author, Saved};
use app::actions::nanos::open_conversation;
use app::actions::tidying::{self, Restored};
use app::actions::{members, nano_choices, runs, spending, usage};
use app::ai::Tidier;
use app::models::{
    Did, Memory, ModelConnection, Nano, Provider, Purpose, PushMessage, Run, RunStatus, SpaceMember, Tidying, Trigger,
    UsageRecord, User,
};
use app::testing::{is_logged, join, login, settle};
use laravel::ai::Agent;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

/// Four in the afternoon in Helsinki.
const AFTERNOON: &str = "2027-01-08T14:00:00Z";
/// A minute after three at night there.
const NIGHT: &str = "2027-01-09T01:01:00Z";

fn go_to(app: &Application, time: &str) {
    app.travel_to(time.parse::<Timestamp>().expect("a time"));
}

/// Someone who has their nanos' memories tidied, and a nano of theirs.
async fn someone(app: &Application) -> laravel::Result<(User, Nano)> {
    go_to(app, AFTERNOON);

    let mut user = User::factory().create().await?;
    update!(user {
        timezone: Some("Europe/Helsinki")
    })
    .await?;
    tidying::turn(&mut user, true).await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&nano).await?;

    Ok((user, nano))
}

/// Someone else in the nano's space.
async fn colleague(nano: &Nano) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    join(&user, nano.space_id).await?;

    Ok(user)
}

async fn membership(user: &User, nano: &Nano) -> laravel::Result<SpaceMember> {
    SpaceMember::query()
        .filter(SpaceMember::user_id.eq(user.id))
        .filter(SpaceMember::space_id.eq(nano.space_id))
        .first_or_fail()
        .await
}

async fn write(nano: &Nano, author: impl Into<Author>, text: &str) -> laravel::Result<u64> {
    let saved = memories::save(nano.space_id, Some(nano.id), author, text).await?;
    assert_eq!(saved, Saved::Done);

    Ok(Memory::query().order_by(Memory::id.desc()).first_or_fail().await?.id)
}

fn by(nano: &Nano, person: &User, unchecked: bool) -> Author {
    Author {
        nano_id: Some(nano.id),
        unchecked,
        ..person.into()
    }
}

/// As many that the nano wrote, from the first on.
async fn fill(nano: &Nano, person: &User, count: usize) -> laravel::Result<Vec<u64>> {
    let mut ids = Vec::new();

    for number in 0..count {
        ids.push(write(nano, by(nano, person, false), &format!("Fact {number}.")).await?);
    }

    Ok(ids)
}

fn change(from: &[u64], text: impl Into<Option<&'static str>>) -> Value {
    json!({ "from": from, "text": text.into(), "why": "Said twice." })
}

fn answer(changes: &[Value]) -> String {
    json!({ "changes": changes }).to_string()
}

async fn texts(nano: &Nano) -> laravel::Result<Vec<String>> {
    Ok(memories::own(nano)
        .await?
        .into_iter()
        .map(|memory| memory.text)
        .collect())
}

/// Have the model answer this once.
async fn tidy(app: &Application, changes: &[Value]) -> laravel::Result<Tidying> {
    let model = Tidier::fake().reply(answer(changes)).prevent_stray_prompts();
    go_to(app, NIGHT);
    tidying::tidy_next().await?;
    model.assert_prompted(|_| true);

    Tidying::query().order_by(Tidying::id.desc()).first_or_fail().await
}

/// A provider that answers its first request only once it's told to, and says when it came. The rest get a hello.
async fn thinking_provider(
    user: &User,
    answer: String,
) -> laravel::Result<(ModelConnection, oneshot::Receiver<()>, oneshot::Sender<()>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = format!("http://{}/v1", listener.local_addr()?);
    let (asked, was_asked) = oneshot::channel();
    let (go_on, may_go_on) = oneshot::channel::<()>();
    let first = Arc::new(Mutex::new(Some((asked, may_go_on, answer))));

    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let first = Arc::clone(&first);

            tokio::spawn(async move {
                let _ = socket.read(&mut vec![0; 262_144]).await;
                let turn = first.lock().expect("the lock").take();
                let (text, field) = if let Some((asked, may_go_on, answer)) = turn {
                    let _ = asked.send(());
                    let _ = may_go_on.await;
                    (answer, "message")
                } else {
                    ("Hello!".to_owned(), "delta")
                };
                let answer = json!({
                    "id": "a",
                    "model": "m",
                    "choices": [{ "index": 0, field: { "content": text }, "finish_reason": "stop" }],
                    "usage": { "prompt_tokens": 30, "completion_tokens": 4, "total_tokens": 34 },
                });
                let (kind, answer) = if field == "delta" {
                    ("text/event-stream", format!("data: {answer}\n\ndata: [DONE]\n\n"))
                } else {
                    ("application/json", answer.to_string())
                };
                let head = format!("HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\nconnection: close");
                let _ = socket
                    .write_all(format!("{head}\r\ncontent-length: {}\r\n\r\n{answer}", answer.len()).as_bytes())
                    .await;
            });
        }
    });

    let connection = create!(ModelConnection {
        user: user,
        provider: Provider::Compatible,
        address: address,
        models: Vec::new(),
        checked: false,
        version: "1",
    })
    .await?;

    Ok((connection, was_asked, go_on))
}

#[laravel::test]
async fn it_merges_rewrites_and_drops_at_night(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let ids = fill(&nano, &user, 10).await?;
    let model = Tidier::fake()
        .reply(answer(&[
            change(&[ids[4], ids[1]], "Facts 1 and 4."),
            change(&[ids[2]], None),
            change(&[ids[3]], "Fact 3, and newer."),
        ]))
        .prevent_stray_prompts();

    // It's not night there yet...
    go_to(&app, "2027-01-09T00:59:00Z");
    tidying::tidy_next().await?;
    model.assert_not_prompted();

    go_to(&app, NIGHT);
    tidying::tidy_next().await?;

    assert_eq!(
        texts(&nano).await?,
        [
            "Fact 0.",
            "Facts 1 and 4.",
            "Fact 3, and newer.",
            "Fact 5.",
            "Fact 6.",
            "Fact 7.",
            "Fact 8.",
            "Fact 9."
        ]
    );
    let merged = Memory::find_or_fail(ids[1]).await?;
    assert_eq!((merged.writer_id, merged.author_id), (user.id, Some(nano.id)));
    assert!(!merged.by_owner && !merged.unchecked);
    assert!(
        merged.updated_at < NIGHT.parse::<Timestamp>().expect("a time"),
        "it's as old as the fact"
    );

    // Nobody hears of it, and it's in no chat...
    assert_eq!(PushMessage::query().count().await?, 0);
    assert_eq!(Run::query().count().await?, 0);

    // The panel shows what changed and why...
    let page = app
        .get(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .reload_only(&["tidyings"])
        .await;
    let entry = &page.page().props["tidyings"][0];
    assert_eq!(entry["person"], Value::Null);
    assert_eq!(entry["changes"][0]["before"][0]["text"], "Fact 1.");
    assert_eq!(entry["changes"][0]["before"][1]["text"], "Fact 4.");
    assert_eq!(entry["changes"][0]["after"], "Facts 1 and 4.");
    assert_eq!(entry["changes"][1]["after"], Value::Null);
    assert_eq!(entry["changes"][1]["why"], "Said twice.");

    Ok(())
}

#[laravel::test]
async fn limits_hold_whatever_the_model_wants(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let ids = fill(&nano, &user, 30).await?;
    // A fifth of 30 may go, and ten may be written...
    let mut changes: Vec<_> = ids[..8].iter().map(|id| change(&[*id], None)).collect();
    changes.push(change(&ids[8..10], "Two in one."));
    changes.extend(
        ids[10..25]
            .iter()
            .map(|id| json!({ "from": [id], "text": format!("New {id}."), "why": "Newer." })),
    );

    let tidying = tidy(&app, &changes).await?;

    let written = tidying.changes.iter().filter(|change| change.after.is_some()).count();
    assert_eq!((tidying.changes.len(), written), (16, 10));
    assert_eq!(memories::own(&nano).await?.len(), 24);
    assert!(
        texts(&nano).await?.contains(&"Fact 8.".to_owned()),
        "a merge takes one away too"
    );

    Ok(())
}

#[laravel::test]
async fn few_memories_lose_two_at_most(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let ids = fill(&nano, &user, 5).await?;

    // Three at once are too many, but the next ones fit...
    tidy(&app, &[change(&ids[..3], None), change(&ids[3..], None)]).await?;

    assert_eq!(texts(&nano).await?, ["Fact 0.", "Fact 1.", "Fact 2."]);

    Ok(())
}

#[laravel::test]
async fn it_never_touches_what_it_may_not(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let member = colleague(&nano).await?;
    let ids = fill(&nano, &user, 5).await?;
    let typed = write(&nano, &user, "Typed by its owner.").await?;
    let others = write(&nano, by(&nano, &member, false), "For someone else.").await?;
    let unchecked = write(&nano, by(&nano, &user, true), "From a web page.").await?;
    memories::save(nano.space_id, None, by(&nano, &user, false), "Shared.").await?;
    let shared = Memory::query().order_by(Memory::id.desc()).first_or_fail().await?.id;
    let before = texts(&nano).await?;

    let model = Tidier::fake()
        .reply(answer(&[
            change(&[typed], "Rewritten."),
            change(&[typed], None),
            change(&[ids[0], typed], "Merged."),
            change(&[ids[0], others], "Merged."),
            change(&[ids[0], unchecked], "Merged."),
            change(&[ids[0], shared], "Merged."),
            change(&[ids[0], 9_999], "Merged."),
            change(&[], "From nothing."),
            change(&[ids[0]], ""),
            change(&[ids[0]], "Fact 1."),
            json!({ "from": [ids[0]], "text": null, "why": " " }),
            json!({ "from": [ids[0]], "text": "x".repeat(1_001), "why": "Longer." }),
        ]))
        .prevent_stray_prompts();
    go_to(&app, NIGHT);
    tidying::tidy_next().await?;

    assert_eq!(texts(&nano).await?, before);
    assert_eq!(memories::shared(nano.space_id).await?.len(), 1);
    // It reads what its owner typed, and nothing of the others...
    model.assert_prompted(|prompt| {
        let asked: Value = serde_json::from_str(&prompt.text).expect("JSON");

        asked["notes"].as_array().map(Vec::len) == Some(5)
            && asked["fixed"].as_array().map(Vec::len) == Some(1)
            && asked["fixed"][0]["text"] == "Typed by its owner."
            && !["someone else", "web page", "Shared"]
                .iter()
                .any(|words| prompt.text.contains(words))
    });

    Ok(())
}

#[laravel::test]
async fn what_nobody_checked_stays_marked_and_apart(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let clean = fill(&nano, &user, 5).await?;
    let mut marked = Vec::new();

    for number in 0..5 {
        marked.push(write(&nano, by(&nano, &user, true), &format!("Page {number}.")).await?);
    }

    // One pile after the other...
    tidy(&app, &[change(&clean[..2], "Facts 0 and 1.")]).await?;
    let tidying = tidy(&app, &[change(&marked[..2], "Pages 0 and 1.")]).await?;

    assert!(tidying.unchecked);
    assert!(!Memory::find_or_fail(clean[0]).await?.unchecked);
    let merged = Memory::find_or_fail(marked[0]).await?;
    assert_eq!((merged.text.as_str(), merged.unchecked), ("Pages 0 and 1.", true));

    assert_eq!(tidying::restore(&tidying, &user, &login()).await?, Restored::Done);
    let back = Memory::find_or_fail(marked[1]).await?;
    assert!(back.unchecked, "coming back clears no mark either");

    Ok(())
}

#[laravel::test]
async fn it_uses_the_model_of_whoever_the_memories_are_for(app: Application) -> laravel::Result<()> {
    let (_, nano) = someone(&app).await?;
    let mut member = colleague(&nano).await?;
    update!(member {
        timezone: Some("Europe/Helsinki")
    })
    .await?;
    let ids = fill(&nano, &member, 6).await?;
    let changes = [change(&ids[..2], "Facts 0 and 1.")];

    // The one who turned it on has none, and the other didn't turn it on...
    let model = Tidier::fake().reply(answer(&changes)).prevent_stray_prompts();
    go_to(&app, NIGHT);
    tidying::tidy_next().await?;
    model.assert_not_prompted();
    drop(model);

    go_to(&app, AFTERNOON);
    tidying::turn(&mut member, true).await?;
    let tidying = tidy(&app, &changes).await?;
    assert_eq!(tidying.user_id, member.id);

    // Once they left, nothing of it costs them anything any more...
    write(&nano, by(&nano, &member, false), "One more.").await?;
    assert!(members::remove(&membership(&member, &nano).await?, &member).await?);
    let model = Tidier::fake().reply(answer(&changes)).prevent_stray_prompts();
    app.travel(1.days());
    tidying::tidy_next().await?;
    model.assert_not_prompted();

    Ok(())
}

#[laravel::test]
async fn it_skips_a_nano_with_nothing_new(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let ids = fill(&nano, &user, 8).await?;
    tidy(&app, &[change(&ids[..2], "Facts 0 and 1.")]).await?;

    let model = Tidier::fake().reply(answer(&[])).prevent_stray_prompts();

    for _ in 0..3 {
        tidying::tidy_next().await?;
        app.travel(1.days());
    }

    model.assert_not_prompted();

    // Something new waits for the next night...
    write(&nano, by(&nano, &user, false), "New.").await?;
    tidying::tidy_next().await?;
    model.assert_not_prompted();
    app.travel(1.days());
    tidying::tidy_next().await?;
    model.assert_prompted_times(1);

    Ok(())
}

#[laravel::test]
async fn one_that_fails_or_is_cut_off_waits_for_the_next_night(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let ids = fill(&nano, &user, 5).await?;
    let before = texts(&nano).await?;

    let model = Tidier::fake().reply("I tidied everything.").prevent_stray_prompts();
    go_to(&app, NIGHT);
    tidying::tidy_next().await?;
    // The server starts again and again...
    tidying::tidy_next().await?;
    model.assert_prompted_times(1);
    drop(model);

    assert_eq!(texts(&nano).await?, before);
    assert_eq!(Tidying::query().first_or_fail().await?.ended_at, None);

    app.travel(1.days());
    let model = Tidier::fake()
        .reply(answer(&[change(&ids[..2], "Facts 0 and 1.")]))
        .prevent_stray_prompts();
    tidying::tidy_next().await?;
    model.assert_prompted_times(1);
    assert_eq!(texts(&nano).await?.len(), 4);

    Ok(())
}

#[laravel::test]
async fn a_pause_or_a_limit_holds_it_back(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    fill(&nano, &user, 5).await?;
    let model = Tidier::fake().reply(answer(&[])).prevent_stray_prompts();

    spending::pause(&user).await?;
    go_to(&app, NIGHT);
    tidying::tidy_next().await?;
    spending::resume(&user, &login()).await?;
    spending::limit(&user, &login(), Some(0.0)).await?;
    tidying::tidy_next().await?;
    model.assert_not_prompted();
    assert_eq!(Tidying::query().count().await?, 0, "the night isn't used up");

    spending::limit(&user, &login(), None).await?;
    tidying::tidy_next().await?;
    model.assert_prompted_times(1);

    Ok(())
}

#[laravel::test]
async fn work_goes_on_meanwhile_and_what_changed_is_left_alone(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let ids = fill(&nano, &user, 10).await?;
    let wanted = answer(&[
        change(&[ids[0], ids[1]], "Facts 0 and 1."),
        change(&[ids[2], ids[3]], "Facts 2 and 3."),
        // It may only be in the way because of the one that's corrected meanwhile...
        change(&[ids[4]], None),
    ]);
    let (connection, asked, go_on) = thinking_provider(&user, wanted).await?;
    nano_choices::set_model(&nano, &user, Some((connection.id, "m".to_owned()))).await?;
    go_to(&app, NIGHT);

    // While the model thinks, someone writes to the nano and corrects a memory...
    let meanwhile = async {
        asked.await.expect("a request");
        runs::enqueue(&nano, &user, Trigger::Message, "Hi").await?;
        settle(&nano).await?;
        let run = Run::query().first_or_fail().await?;
        assert_eq!(run.status, RunStatus::Completed);
        let memory = Memory::find_or_fail(ids[1]).await?;
        memories::correct(&memory, by(&nano, &user, false), None, "Corrected.").await?;
        go_on.send(()).expect("a model that thinks");

        Ok(())
    };
    tokio::try_join!(tidying::tidy_next(), meanwhile)?;

    let now = texts(&nano).await?;
    assert_eq!(now[..4], ["Fact 0.", "Corrected.", "Facts 2 and 3.", "Fact 4."]);
    assert_eq!(now.len(), 9);

    usage::settle().await;
    let counted = UsageRecord::query()
        .filter(UsageRecord::purpose.eq(Purpose::Tidy))
        .get()
        .await?;
    assert_eq!(counted.len(), 1);
    assert_eq!((counted[0].user_id, counted[0].nano_id), (user.id, Some(nano.id)));

    Ok(())
}

#[laravel::test]
async fn it_is_off_until_someone_turns_it_on(app: Application) -> laravel::Result<()> {
    go_to(&app, AFTERNOON);
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    fill(&nano, &user, 5).await?;
    let model = Tidier::fake().reply(answer(&[])).prevent_stray_prompts();

    app.travel(1.days());
    tidying::tidy_next().await?;
    app.put("/settings/tidying")
        .acting_as(&user)
        .json(json!({ "tidy": true }))
        .await
        .assert_redirect();
    let user = User::find_or_fail(user.id).await?;
    app.get("/settings/memory")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("nanosTidy", true);
    // Not in the middle of the day it was turned on...
    tidying::tidy_next().await?;
    model.assert_not_prompted();

    app.travel(1.days());
    tidying::tidy_next().await?;
    model.assert_prompted_times(1);

    app.put("/settings/tidying")
        .acting_as(&user)
        .json(json!({ "tidy": false }))
        .await
        .assert_redirect();
    write(&nano, by(&nano, &user, false), "New.").await?;
    app.travel(1.days());
    tidying::tidy_next().await?;
    model.assert_prompted_times(1);

    Ok(())
}

#[laravel::test]
async fn everything_comes_back_as_it_was(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let ids = fill(&nano, &user, 10).await?;
    let before = memories::own(&nano).await?;
    let tidying = tidy(&app, &[change(&ids[..2], "Facts 0 and 1."), change(&[ids[2]], None)]).await?;
    let address = format!("/tidyings/{}/restore", tidying.id);

    for _ in 0..2 {
        app.post(&address).acting_as(&user).await.assert_redirect();
    }

    let after = memories::own(&nano).await?;
    let said = |memories: &[Memory]| -> Vec<_> {
        memories
            .iter()
            .map(|memory| {
                (
                    memory.id,
                    memory.text.clone(),
                    memory.author_id,
                    memory.created_at,
                    memory.updated_at,
                )
            })
            .collect()
    };
    assert_eq!(said(&after), said(&before));
    let restored = Tidying::find_or_fail(tidying.id).await?;
    assert_eq!((restored.restored_by, restored.stayed), (Some(user.id), 0));

    // The next night leaves those alone, also with something new...
    app.travel(1.hours());
    write(&nano, by(&nano, &user, false), "New.").await?;
    app.travel(1.days());
    let model = Tidier::fake()
        .reply(answer(&[
            change(&ids[..2], "Again."),
            change(&ids[3..5], "Facts 3 and 4."),
        ]))
        .prevent_stray_prompts();
    tidying::tidy_next().await?;
    model.assert_prompted_times(1);
    let now = texts(&nano).await?;
    assert_eq!(now[..4], ["Fact 0.", "Fact 1.", "Fact 2.", "Facts 3 and 4."]);
    assert!(is_logged(Did::MemoriesRestored).await?);

    Ok(())
}

#[laravel::test]
async fn what_changed_since_stays_beside_what_comes_back(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let ids = fill(&nano, &user, 20).await?;
    let tidying = tidy(
        &app,
        &[
            change(&ids[..2], "Facts 0 and 1."),
            change(&ids[2..4], "Facts 2 and 3."),
            change(&ids[4..6], "Facts 4 and 5."),
        ],
    )
    .await?;

    // One is corrected, one is vouched for as it is, and one is deleted...
    let corrected = Memory::find_or_fail(ids[0]).await?;
    memories::correct(&corrected, by(&nano, &user, false), None, "Fact 1 is wrong.").await?;
    let vouched = Memory::find_or_fail(ids[2]).await?;
    memories::correct(&vouched, &user, None, "Facts 2 and 3.").await?;
    memories::forget(&Memory::find_or_fail(ids[4]).await?, None).await?;

    assert_eq!(tidying::restore(&tidying, &user, &login()).await?, Restored::Done);

    let mut now = texts(&nano).await?;
    now.sort();
    for text in [
        "Fact 0.",
        "Fact 1.",
        "Fact 2.",
        "Fact 3.",
        "Fact 4.",
        "Fact 5.",
        "Fact 1 is wrong.",
        "Facts 2 and 3.",
    ] {
        assert!(now.iter().any(|now| now == text), "{text} is gone: {now:?}");
    }
    assert_eq!(now.len(), 22);
    assert!(Memory::find_or_fail(ids[2]).await?.by_owner);
    assert_eq!(Tidying::find_or_fail(tidying.id).await?.stayed, 2);

    Ok(())
}

#[laravel::test]
async fn nothing_is_lost_when_there_is_no_room(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let mut ids = fill(&nano, &user, 5).await?;
    ids.push(write(&nano, by(&nano, &user, false), &"a".repeat(1_000)).await?);
    let tidying = tidy(&app, &[change(&[ids[5]], None)]).await?;

    for number in 10..25 {
        write(&nano, &user, &format!("{number}{}", "b".repeat(990))).await?;
    }

    write(&nano, &user, &"c".repeat(700)).await?;
    let before = texts(&nano).await?;

    app.post(format!("/tidyings/{}/restore", tidying.id))
        .acting_as(&user)
        .await
        .assert_invalid(&["tidying"]);
    assert_eq!(texts(&nano).await?, before);
    assert_eq!(Tidying::find_or_fail(tidying.id).await?.restored_at, None);

    Ok(())
}

#[laravel::test]
async fn a_marked_copy_keeps_nothing_from_coming_back(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let ids = fill(&nano, &user, 5).await?;
    let tidying = tidy(&app, &[change(&ids[..2], None)]).await?;
    write(&nano, by(&nano, &user, true), "Fact 0.").await?;
    write(&nano, by(&nano, &user, false), "Fact 1.").await?;

    assert_eq!(tidying::restore(&tidying, &user, &login()).await?, Restored::Done);

    let now = memories::own(&nano).await?;
    let marks = |text: &str| -> Vec<bool> {
        now.iter()
            .filter(|memory| memory.text == text)
            .map(|memory| memory.unchecked)
            .collect()
    };
    assert_eq!(marks("Fact 0."), [false, true]);
    assert_eq!(marks("Fact 1."), [false]);

    Ok(())
}

#[laravel::test]
async fn someone_elses_copy_keeps_nothing_from_coming_back(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let member = colleague(&nano).await?;
    let ids = fill(&nano, &user, 5).await?;
    let tidying = tidy(&app, &[change(&ids[..1], None)]).await?;
    write(&nano, by(&nano, &member, false), "Fact 0.").await?;

    assert_eq!(tidying::restore(&tidying, &user, &login()).await?, Restored::Done);
    assert_eq!(Memory::find_or_fail(ids[0]).await?.writer_id, user.id);
    assert_eq!(texts(&nano).await?.len(), 6);

    Ok(())
}

#[laravel::test]
async fn a_nano_as_a_file_has_what_its_memory_says_now(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let clean = fill(&nano, &user, 5).await?;
    let mut marked = Vec::new();

    for number in 0..5 {
        marked.push(write(&nano, by(&nano, &user, true), &format!("Page {number}.")).await?);
    }

    tidy(&app, &[change(&clean[..3], "Facts 0, 1 and 2.")]).await?;
    let tidying = tidy(&app, &[change(&marked[..2], "Pages 0 and 1.")]).await?;
    let export = async || -> laravel::Result<String> {
        Ok(app
            .get(format!("/nanos/{}/export", nano.id))
            .acting_as(&user)
            .await
            .assert_ok()
            .text()
            .to_owned())
    };

    let page = export().await?;
    assert!(page.contains("Facts 0, 1 and 2."));
    assert!(!page.contains("Fact 0.") && !page.contains("Pages 0 and 1."));

    // Coming back doesn't let out what nobody checked either...
    assert_eq!(tidying::restore(&tidying, &user, &login()).await?, Restored::Done);
    assert!(!export().await?.contains("Page 0."));

    Ok(())
}

#[laravel::test]
async fn what_someone_types_is_theirs_even_if_the_nano_had_it(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let ids = fill(&nano, &user, 6).await?;
    app.post(format!("/nanos/{}/memories", nano.id))
        .acting_as(&user)
        .json(json!({ "text": "Fact 0." }))
        .await
        .assert_invalid(&["text"]);

    tidy(&app, &[change(&ids[..1], None), change(&ids[1..2], None)]).await?;
    assert_eq!(texts(&nano).await?[..2], ["Fact 0.", "Fact 2."]);

    // Once the nano rewrites it, it's the nano's again...
    let memory = Memory::find_or_fail(ids[0]).await?;
    memories::correct(&memory, by(&nano, &user, false), None, "Fact 0, corrected.").await?;
    assert!(!Memory::find_or_fail(ids[0]).await?.settled);

    Ok(())
}

#[laravel::test]
async fn one_that_is_too_full_can_still_get_shorter(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let ids = fill(&nano, &user, 5).await?;

    for letter in 'a'..='q' {
        create!(Memory {
            space_id: nano.space_id,
            writer_id: user.id,
            nano_id: Some(nano.id),
            by_owner: true,
            text: letter.to_string().repeat(1_000),
        })
        .await?;
    }

    tidy(
        &app,
        &[
            change(&ids[..2], "Facts 0, 1."),
            change(&[ids[2]], "Fact 2, and longer."),
        ],
    )
    .await?;

    assert_eq!(texts(&nano).await?[..3], ["Facts 0, 1.", "Fact 2.", "Fact 3."]);

    Ok(())
}

#[laravel::test]
async fn the_model_goes_by_their_calendar(app: Application) -> laravel::Result<()> {
    let (mut user, nano) = someone(&app).await?;
    update!(user {
        timezone: Some("America/Los_Angeles")
    })
    .await?;
    fill(&nano, &user, 5).await?;

    // The server was off all day, and it's the evening of the 9th there...
    go_to(&app, "2027-01-10T04:00:00Z");
    let model = Tidier::fake().reply(answer(&[])).prevent_stray_prompts();
    tidying::tidy_next().await?;

    model.assert_prompted(|prompt| {
        let asked: Value = serde_json::from_str(&prompt.text).expect("JSON");

        asked["today"] == "2027-01-09" && asked["notes"][0]["saved"] == "2027-01-08"
    });

    Ok(())
}

#[laravel::test]
async fn after_seven_days_nothing_is_kept(app: Application) -> laravel::Result<()> {
    let (user, nano) = someone(&app).await?;
    let ids = fill(&nano, &user, 6).await?;
    let tidying = tidy(&app, &[change(&ids[..2], "Facts 0 and 1.")]).await?;

    app.travel(6.days());
    app.tick("forget-old-tidyings").await?;
    assert_eq!(tidying::journal(&nano, &user).await?.len(), 1);

    app.travel(1.days());
    assert_eq!(tidying::restore(&tidying, &user, &login()).await?, Restored::Gone);
    app.tick("forget-old-tidyings").await?;
    assert!(tidying::journal(&nano, &user).await?.is_empty());
    assert!(Tidying::find_or_fail(tidying.id).await?.changes.is_empty());

    // It still knows that there's nothing new...
    let model = Tidier::fake().reply(answer(&[])).prevent_stray_prompts();
    tidying::tidy_next().await?;
    model.assert_not_prompted();

    Ok(())
}
