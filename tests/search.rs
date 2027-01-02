//! Finding what was said, in every chat someone may open.

use std::time::Instant;

use app::actions::guests::{self, Joined, Terms, Visit};
use app::actions::nanos::open_conversation;
use app::actions::{chats, group_chats, groups, invites, members, nano_choices, pages, routines, runs, search};
use app::ai::NanoAgent;
use app::models::{ApprovalMode, Group, GroupMessage, GuestRole, Nano, PageKind, Run, SpaceMember, Trigger, User};
use app::services::sandbox::Sandbox;
use app::testing::{join, login, owner, settle, settle_all};
use laravel::ai::{Agent, Message, Reply};
use laravel::db;
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::Value;

async fn named(user: &User, name: &str) -> laravel::Result<Nano> {
    let mut nano = Nano::factory().of(user).create().await?;
    update!(nano { name: name }).await?;
    nano_choices::set_mode(&nano, user, Some(ApprovalMode::Never)).await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

/// Someone with a nano, a colleague in the same space, and a stranger.
async fn people(app: &Application) -> laravel::Result<(User, User, User, Nano)> {
    app.swap(Sandbox::fake());
    let ann = User::factory().create().await?;
    let pip = named(&ann, "Pip").await?;
    let ben = User::factory().create().await?;
    join(&ben, pip.space_id).await?;

    Ok((ann, ben, User::factory().create().await?, pip))
}

async fn say(nano: &Nano, person: &User, text: &str) -> laravel::Result<()> {
    runs::enqueue(nano, person, Trigger::Message, text).await?;

    settle(nano).await
}

async fn results(person: &User, query: &str) -> laravel::Result<Value> {
    Ok(serde_json::to_value(search::search(person, query, 0).await?)?)
}

/// What a search finds, as who wrote it and what it says.
async fn found(person: &User, query: &str) -> laravel::Result<Vec<(String, String)>> {
    let results = results(person, query).await?;
    let found = results["found"].as_array().expect("found");

    Ok(found
        .iter()
        .map(|found| {
            let by = found["by"]["name"].as_str().or(found["by"]["kind"].as_str());
            let pieces = found["excerpt"].as_array().expect("pieces");
            let text = pieces.iter().filter_map(|piece| piece["text"].as_str()).collect();

            (by.unwrap_or_default().to_owned(), text)
        })
        .collect())
}

fn said(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter()
        .map(|(by, text)| ((*by).to_owned(), (*text).to_owned()))
        .collect()
}

/// How many messages the index has, in both kinds of chats.
async fn indexed() -> laravel::Result<(u64, u64)> {
    let count = async |table: &'static str| -> laravel::Result<u64> { db::table(table).count().await };

    Ok((count("chat_words").await?, count("group_words").await?))
}

#[laravel::test]
async fn it_finds_words_in_every_chat_someone_may_open(app: Application) -> laravel::Result<()> {
    let (ann, ben, stranger, pip) = people(&app).await?;
    // In a space of Ben's that Ann isn't in...
    let scout = named(&ben, "Scout").await?;
    let _model = NanoAgent::fake()
        .reply("The **code word** is Ångström.")
        .reply("A code word? Plum.")
        .prevent_stray_prompts();
    say(&pip, &ann, "Pick a code word").await?;
    say(&scout, &ben, "Another code word, please").await?;

    let ann_finds = said(&[("Pip", "The code word is Ångström."), ("you", "Pick a code word")]);
    assert_eq!(found(&ann, "WORD code").await?, ann_finds);
    assert_eq!(found(&ann, "angstrom").await?.len(), 1);
    assert_eq!(
        found(&ben, "code word").await?,
        said(&[
            ("Scout", "A code word? Plum."),
            ("you", "Another code word, please"),
            ("Pip", "The code word is Ångström."),
            (&ann.name, "Pick a code word"),
        ])
    );
    assert!(found(&stranger, "code word").await?.is_empty());
    // Accents don't matter in short words either, alone or with longer ones...
    assert_eq!(found(&ann, "word an").await?, ann_finds[..1]);
    assert_eq!(found(&ann, "AN").await?, ann_finds[..1]);

    // Only someone with several spaces needs to hear which one it is...
    let (one, two) = (results(&ann, "plum angstrom").await?, results(&ben, "code").await?);
    assert_eq!(one["chats"], json!([]));
    assert_eq!(two["chats"].as_array().map(Vec::len), Some(2));
    assert!(two["chats"][0]["space"].is_string());
    assert!(results(&ann, "code").await?["chats"][0]["space"].is_null());

    // On the page it's the same...
    let page = app.get("/search?q=plum").acting_as(&ann).await;
    page.assert_ok().assert_inertia().equals("results.found", json!([]));
    let page = app.get("/search?q=plum").acting_as(&ben).await;
    page.assert_ok()
        .assert_inertia()
        .equals("results.found.0.chat", format!("/nanos/{}", scout.id));

    // Short words aren't in the index, and nothing found has only some of them...
    assert_eq!(
        found(&ben, "pl").await?,
        said(&[("Scout", "A code word? Plum."), ("you", "Another code word, please"),])
    );
    assert_eq!(found(&ben, "a? plum").await?.len(), 0);
    assert!(found(&ann, "pl").await?.is_empty());
    assert!(found(&ann, "  ").await?.is_empty() && found(&ann, "\" OR %").await?.is_empty());

    // Whoever leaves finds nothing any more, and an archived nano's chat is still there...
    let member = SpaceMember::query()
        .filter(SpaceMember::user_id.eq(ben.id))
        .filter(SpaceMember::space_id.eq(pip.space_id))
        .first_or_fail()
        .await?;
    assert!(members::remove(&member, &ann).await?);
    assert!(found(&ben, "angstrom").await?.is_empty());
    app.post(format!("/nanos/{}/archive", pip.id))
        .acting_as(&ann)
        .await
        .assert_redirect();
    assert_eq!(results(&ann, "angstrom").await?["chats"][0]["archived"], true);

    Ok(())
}

#[laravel::test]
async fn it_finds_nothing_that_a_chat_hides(app: Application) -> laravel::Result<()> {
    let (ann, ben, _, pip) = people(&app).await?;
    let _model = NanoAgent::fake()
        .reply("Plum rain at noon.")
        .reply("NO_RESPONSE")
        .reply("Plums have stones.")
        .prevent_stray_prompts();
    app.post(format!("/nanos/{}/routines", pip.id))
        .acting_as(&ann)
        .json(json!({
            "name": "Rain watch",
            "instruction": "Tell me of plum rain.",
            "when": { "kind": "hourly", "minute": 0 },
        }))
        .await
        .assert_redirect();
    assert_eq!(routines::of(pip.id).await?.len(), 1);

    for _ in 0..2 {
        app.travel(1.hours());
        app.tick("start-due-routines").await?;
        settle(&pip).await?;
    }

    // Neither what the routine is told, nor the run that had nothing to say...
    let rain = said(&[("Pip", "Plum rain at noon.")]);
    assert_eq!(found(&ann, "plum").await?, rain);
    assert_eq!(found(&ben, "plum").await?, rain);
    assert!(found(&ann, "response").await?.is_empty());

    // What a guest of an artifact writes is in no chat of the space, also not for whoever pays...
    let page = pages::make_source(
        &pip,
        &Sandbox::fake(),
        PageKind::Html,
        None,
        "Trip",
        "<!doctype html><h1>Trip</h1><script>nanocrew.shared.get('votes')</script>".to_owned(),
        false,
    )
    .await?;
    let terms = Terms {
        role: GuestRole::Participant,
        days: None,
        most_uses: None,
    };
    let (_, link) = guests::invite(&page, &login(), &ann, terms).await?.expect("a link");
    let Joined::In(token) = guests::join(page.id, &invites::hash(&link), "Mia").await? else {
        panic!("the link didn't work");
    };
    let (Visit { .. }, _) = guests::let_in(page.id, &token).await?.expect("a guest");
    app.post(format!("/guest/{}/messages", page.id))
        .cookie("guest", &token)
        .json(json!({ "text": "Do plums have stones?" }))
        .await
        .assert_redirect();
    settle(&pip).await?;
    assert!(Run::query().filter(Run::trigger.eq(Trigger::Guest)).exists().await?);

    for person in [&ann, &ben] {
        assert_eq!(found(person, "plum").await?, rain);
        assert!(
            found(person, "st")
                .await?
                .iter()
                .all(|(_, text)| !text.contains("stones"))
        );
    }

    Ok(())
}

#[laravel::test]
async fn what_a_nano_did_is_not_something_it_said(app: Application) -> laravel::Result<()> {
    let (ann, ben, _, pip) = people(&app).await?;
    let _model = NanoAgent::fake()
        .script([
            Reply::call("run_command", json!({ "command": "echo peach" })),
            Reply::text("Mailed the plum."),
        ])
        .prevent_stray_prompts();
    say(&pip, &ann, "Mail it").await?;

    for person in [&ann, &ben] {
        assert!(found(person, "peach").await?.is_empty());
        assert_eq!(found(person, "plum").await?, said(&[("Pip", "Mailed the plum.")]));
    }

    Ok(())
}

#[laravel::test]
async fn nanos_writing_to_each_other_are_found_in_both_chats(app: Application) -> laravel::Result<()> {
    let (ann, _, _, pip) = people(&app).await?;
    let scout = named(&ann, "Scout").await?;
    let _model = NanoAgent::fake()
        .script([
            Reply::call("ask_nano", json!({ "id": scout.id, "request": "Where is the hat?" })),
            Reply::text("I asked Scout."),
        ])
        .reply("The hat is in the attic.")
        .reply("It's up there.")
        .prevent_stray_prompts();
    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Find my things").await?;
    settle_all().await?;

    let results = results(&ann, "hat").await?;
    let found = results["found"].as_array().expect("found");
    let places: Vec<(&str, &str)> = found
        .iter()
        .map(|found| {
            (
                found["chat"].as_str().unwrap_or(""),
                found["by"]["name"].as_str().unwrap_or(""),
            )
        })
        .collect();
    let (pips, scouts) = (format!("/nanos/{}", pip.id), format!("/nanos/{}", scout.id));
    assert_eq!(
        places,
        [
            (pips.as_str(), "Scout"),
            (scouts.as_str(), "Scout"),
            (scouts.as_str(), "Pip")
        ]
    );

    // And the chat opens at it, with what it needs to show it...
    talk_long(&pip, 300).await?;
    let key = found[0]["key"].as_str().expect("a key");
    let part = serde_json::to_value(chats::around(&pip, &ann, key).await?)?;
    assert!(
        part["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .any(|entry| entry["key"] == key)
    );
    assert_eq!(part["exchanges"][0]["answer"], "The hat is in the attic.");

    // Another nano's chat doesn't have it...
    talk_long(&scout, 300).await?;
    assert!(chats::around(&scout, &ann, key).await?.is_none());
    assert!(chats::around(&scout, &ann, "run-999").await?.is_none());

    Ok(())
}

#[laravel::test]
async fn groups_are_searched_too(app: Application) -> laravel::Result<()> {
    let (ann, ben, stranger, pip) = people(&app).await?;
    let scout = named(&ann, "Scout").await?;
    let group = groups::start(pip.space_id, &ann, "Launch", &[pip.id, scout.id])
        .await?
        .expect("a group");
    let _model = NanoAgent::fake().reply("The *plum* is ripe.").prevent_stray_prompts();
    groups::post(&group, &ann, "@Pip how is the plum?", &[pip.id])
        .await?
        .expect("sent");
    settle_all().await?;
    app.post(format!("/groups/{}/messages", group.id))
        .acting_as(&ben)
        .json(json!({ "message": "Plum lunch?", "for_people": true }))
        .await
        .assert_redirect();
    settle_all().await?;

    // Each once, though the nano has its own copy in what it reads...
    assert_eq!(
        found(&ann, "plum").await?,
        said(&[
            (&ben.name, "Plum lunch?"),
            ("Pip", "The plum is ripe."),
            ("you", "@Pip how is the plum?"),
        ])
    );
    assert!(found(&stranger, "plum").await?.is_empty());
    let place = &results(&ann, "plum").await?["chats"][0];
    assert_eq!((&place["name"], &place["is_group"]), (&json!("Launch"), &json!(true)));
    assert_eq!(place["faces"].as_array().map(Vec::len), Some(2));

    // An old one opens with what's around it, and one on the page needs nothing...
    let first = GroupMessage::query()
        .order_by(GroupMessage::id.asc())
        .first_or_fail()
        .await?;
    let key = format!("message-{}", first.id);
    assert!(group_chats::around(&group, &ann, &key).await?.is_none());
    fill_group(&group, &ann, 300).await?;
    let address = format!("/groups/{}?around={key}", group.id);
    let part = serde_json::to_value(group_chats::around(&group, &ann, &key).await?)?;
    assert_eq!(part["entries"][0]["key"], key);
    assert_eq!(part["entries"].as_array().map(Vec::len), Some(21));
    assert_eq!((&part["gap_before"], &part["gap_after"]), (&json!(false), &json!(true)));
    app.get(&address).acting_as(&ann).await.assert_ok();
    app.get(&address).acting_as(&stranger).await.assert_not_found();

    // A message of another group isn't there...
    let other = groups::start(pip.space_id, &ann, "Other", &[pip.id])
        .await?
        .expect("a group");
    fill_group(&other, &ann, 300).await?;
    assert!(group_chats::around(&other, &ann, &key).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn the_index_follows_every_change(app: Application) -> laravel::Result<()> {
    let (ann, _, _, pip) = people(&app).await?;
    let group = groups::start(pip.space_id, &ann, "Launch", &[pip.id])
        .await?
        .expect("a group");
    let _model = NanoAgent::fake().reply("A plum.").prevent_stray_prompts();
    say(&pip, &ann, "Name a fruit").await?;
    fill_group(&group, &ann, 3).await?;
    assert_eq!(indexed().await?, (2, 3));

    let row = || db::table("agent_conversation_messages").filter(db::col("role").eq("assistant"));
    row()
        .update(db::values! { content: "A peach.", payload: serde_json::to_string(&Message::assistant("A peach."))? })
        .await?;
    assert!(found(&ann, "plum").await?.is_empty());
    assert_eq!(found(&ann, "peach").await?.len(), 1);

    db::query!(
        "UPDATE agent_conversation_messages SET meta = json_set(COALESCE(meta, '{{}}'), '$.quiet', json('true'))
        WHERE role = 'assistant'"
    )
    .statement()
    .await?;
    assert!(found(&ann, "peach").await?.is_empty());
    assert_eq!(indexed().await?, (1, 3));

    db::table("group_messages")
        .update(db::values! { text: "Cherries" })
        .await?;
    assert!(found(&ann, "message").await?.is_empty());
    assert_eq!(found(&ann, "cherries").await?.len(), 3);

    group.delete().await?;
    app.delete(format!("/nanos/{}", pip.id))
        .acting_as(&ann)
        .await
        .assert_redirect();
    assert!(Nano::query().filter(Nano::id.eq(pip.id)).first().await?.is_none());
    assert_eq!(indexed().await?, (0, 0));

    Ok(())
}

/// Most of it says something else than what's looked for.
async fn talk_long(nano: &Nano, messages: u64) -> laravel::Result<()> {
    let conversation = nano.conversation_id.as_str();
    let asked = serde_json::to_string(&Message::user("WORDS"))?;
    let answered = serde_json::to_string(&Message::assistant("WORDS"))?;

    db::query!(
        "WITH RECURSIVE past(n, words) AS (
            SELECT 1, 'The first' UNION ALL
            SELECT n + 1, 'Message ' || n || ' is about ' || hex(randomblob(200)) || CASE n WHEN 7 THEN ' a quince' ELSE '' END
            FROM past WHERE n < {messages}
        )
        INSERT INTO agent_conversation_messages
            (conversation_id, agent, role, status, content, payload, created_at)
        SELECT {conversation}, 'nano', CASE n % 2 WHEN 1 THEN 'user' ELSE 'assistant' END, 'completed', words,
            replace(CASE n % 2 WHEN 1 THEN {asked} ELSE {answered} END, 'WORDS', words), datetime('2020-01-01', n || ' minutes')
        FROM past"
    )
    .statement()
    .await?;

    Ok(())
}

async fn fill_group(group: &Group, person: &User, messages: u64) -> laravel::Result<()> {
    db::query!(
        "WITH RECURSIVE past(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM past WHERE n < {messages})
        INSERT INTO group_messages (group_id, user_id, text, recipients, created_at, updated_at)
        SELECT {group.id}, {person.id}, 'Message ' || n, '[]', datetime('2030-01-01'), datetime('2030-01-01') FROM past"
    )
    .statement()
    .await?;

    Ok(())
}

/// Far more than it takes, because the machine may be busy. Looking through them all takes about as long as this.
#[laravel::test]
async fn it_stays_fast_with_50_000_messages(app: Application) -> laravel::Result<()> {
    let (ann, _, stranger, pip) = people(&app).await?;
    let start = Instant::now();

    for _ in 0..19 {
        talk_long(&named(&ann, "Other").await?, 2_500).await?;
    }

    talk_long(&pip, 2_500).await?;
    println!("50,000 messages saved in {:?}", start.elapsed());

    for (person, query, expected) in [
        (&ann, "quince", 20),
        (&ann, "message about", 51),
        (&ann, "nowhere", 0),
        (&ann, "qu", 20),
        (&ann, "message zq", 0),
        (&ann, "message qu", 20),
        (&stranger, "message about", 0),
    ] {
        let start = Instant::now();
        let results = results(person, query).await?;
        let took = start.elapsed();
        println!("{query:?}: {took:?}");

        assert_eq!(results["found"].as_array().map(Vec::len), Some(expected.min(50)));
        assert_eq!(results["more"].is_null(), expected <= 50);
        assert!(took.as_secs() < 2, "{query:?} took {took:?}");
    }

    Ok(())
}
