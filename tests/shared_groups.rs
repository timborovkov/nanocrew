//! Groups and work between nanos, when several people use the same ones.

use std::time::Duration;

use app::actions::approvals::Gate;
use app::actions::nanos::open_conversation;
use app::actions::{chats, group_chats, groups, members, nano_choices, runs, spaces};
use app::ai::NanoAgent;
use app::models::{
    ApprovalMode, ChatId, Exchange, ExchangeStatus, Group, GroupMessage, Nano, Run, RunStatus, SpaceMember, Trigger,
    User,
};
use app::services::sandbox::Sandbox;
use app::testing::{join, settle_all, space_of};
use laravel::ai::{Agent, Reply};
use laravel::http::client;
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::Value;

/// Ann and her nanos in a group, Ben who's in the same space, and Cat who isn't.
struct Home {
    ann: User,
    ben: User,
    cat: User,
    pip: Nano,
    scout: Nano,
    group: Group,
}

async fn named(user: &User, name: &str) -> laravel::Result<Nano> {
    let mut nano = Nano::factory().of(user).create().await?;
    update!(nano { name: name }).await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

async fn home() -> laravel::Result<Home> {
    let mut people = Vec::new();

    for name in ["Ann", "Ben", "Cat"] {
        let mut user = User::factory().create().await?;
        update!(user {
            name: name,
            approval_mode: ApprovalMode::Ask
        })
        .await?;
        people.push(user);
    }

    let [ann, ben, cat] = people.try_into().expect("three");
    join(&ben, space_of(&ann)).await?;
    let pip = named(&ann, "Pip").await?;
    let scout = named(&ann, "Scout").await?;
    let group = groups::start(pip.space_id, &ann, "Launch", &[pip.id, scout.id])
        .await?
        .expect("a group");

    Ok(Home {
        ann,
        ben,
        cat,
        pip,
        scout,
        group,
    })
}

fn with_a_server_key() -> Application {
    app::testing::configure()
        .with_env("ANTHROPIC_API_KEY", "sk-ant-from-the-server")
        .create()
}

fn anthropic_says(text: &str) -> String {
    [
        json!({ "type": "message_start", "message": { "id": "m", "type": "message", "role": "assistant", "content": [], "model": "x", "usage": { "input_tokens": 1, "output_tokens": 0 } } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": text } }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 1 } }),
        json!({ "type": "message_stop" }),
    ]
    .iter()
    .map(|event| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap_or_default()))
    .collect()
}

impl Home {
    async fn say(&self, person: &User, text: &str, to: &Nano) -> laravel::Result<()> {
        let text = format!("@{} {text}", to.name);
        groups::post(&self.group, person, &text, &[to.id]).await?.expect("sent");

        settle_all().await
    }

    async fn tell_people(&self, app: &Application, person: &User, text: &str) -> laravel::Result<()> {
        app.post(format!("{}/messages", self.url()))
            .acting_as(person)
            .json(json!({ "message": text, "for_people": true }))
            .await
            .assert_redirect();

        settle_all().await
    }

    async fn chat(&self, viewer: &User) -> laravel::Result<Value> {
        Ok(serde_json::to_value(group_chats::load(&self.group, viewer).await?)?)
    }

    fn url(&self) -> String {
        format!("/groups/{}", self.group.id)
    }
}

async fn statuses(nano: &Nano) -> laravel::Result<Vec<RunStatus>> {
    let runs = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.asc())
        .get()
        .await?;

    Ok(runs.into_iter().map(|run| run.status).collect())
}

fn command(command: &str) -> Reply {
    Reply::call("run_command", json!({ "command": command }))
}

fn asks(nano: &Nano) -> Reply {
    Reply::call("ask_nano", json!({ "id": nano.id, "request": "Help with this" }))
}

#[laravel::test]
async fn everyone_in_the_space_shares_its_groups(app: Application) -> laravel::Result<()> {
    let home = home().await?;
    let Home { ann, ben, cat, .. } = &home;
    let url = home.url();

    for member in [ann, ben] {
        app.get(&url)
            .acting_as(member)
            .await
            .assert_ok()
            .assert_inertia()
            .has_count("groups", 1)
            .equals("isShared", true)
            .equals("mayDelete", member.id == ann.id);
    }

    app.get("/")
        .acting_as(cat)
        .await
        .assert_inertia()
        .has_count("groups", 0);

    // A nano of another space can't join, whoever adds it...
    let theirs = named(cat, "Rex").await?;
    app.patch(&url)
        .acting_as(ben)
        .json(json!({ "nanos": { "join": [theirs.id] } }))
        .await
        .assert_status(422);
    app.post("/groups")
        .acting_as(cat)
        .json(json!({ "name": "Mine", "nanos": [home.pip.id, theirs.id] }))
        .await
        .assert_status(422);

    // Ben may name it, but only Ann may delete it...
    app.patch(&url)
        .acting_as(ben)
        .json(json!({ "name": "Trip" }))
        .await
        .assert_redirect();
    let group = Group::find_or_fail(home.group.id).await?;
    assert_eq!((group.name.as_str(), group.name_by), ("Trip", Some(ben.id)));
    app.delete(&url).acting_as(ben).await.assert_forbidden();
    app.delete(&url).acting_as(ann).await.assert_redirect();
    assert_eq!(Group::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_card_in_a_group_is_only_for_who_it_asks(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let home = home().await?;
    let Home { ann, ben, .. } = &home;
    let _fake = NanoAgent::fake()
        .script([command("cat bens-secret")])
        .prevent_stray_prompts();

    home.say(ben, "Look for it", &home.pip).await?;

    let (anns, bens) = (home.chat(ann).await?, home.chat(ben).await?);
    let card = |chat: &Value| chat["members"][0]["cards"][0].clone();
    assert_eq!(card(&anns)["person"], "Ben");
    assert_eq!(card(&anns)["questions"], json!([]));
    assert!(!anns.to_string().contains("bens-secret"), "{anns}");
    assert!(card(&bens)["person"].is_null() && bens.to_string().contains("bens-secret"));

    // Everyone reads who wrote what, and it's only marked as someone else's for the others...
    assert_eq!(anns["lines"][0]["writer"], "Ben");
    assert!(bens["lines"][0]["writer"].is_null());

    for (person, status, preview) in [
        (ann, "ready", "Ben: @Pip Look for it"),
        (ben, "waiting", "@Pip Look for it"),
    ] {
        spaces::open(person, home.pip.space_id).await?;
        app.get("/")
            .acting_as(&User::find_or_fail(person.id).await?)
            .await
            .assert_inertia()
            .equals("groups.0.status", status)
            .equals("groups.0.preview", preview);
    }

    // She can't answer for him, not even with all she'd need to know...
    let bens = card(&bens);
    let answer = json!({
        "message_id": bens["message_id"],
        "calls": [bens["questions"][0]["id"]],
        "approve": true,
        "always": false,
    });
    app.post(format!("/nanos/{}/approvals", home.pip.id))
        .acting_as(ann)
        .json(answer)
        .await
        .assert_not_found();
    assert_eq!(statuses(&home.pip).await?, [RunStatus::Waiting]);

    // ...and her "stop" leaves it.
    app.post(format!("{}/stop", home.url()))
        .acting_as(ann)
        .await
        .assert_redirect();
    settle_all().await?;
    assert_eq!(statuses(&home.pip).await?, [RunStatus::Waiting]);

    Ok(())
}

#[laravel::test(app = with_a_server_key)]
async fn a_nano_knows_who_said_what_in_a_group(_app: Application) -> laravel::Result<()> {
    let home = home().await?;
    let Home {
        ann, ben, pip, scout, ..
    } = &home;
    let http = client::fake().with("api.anthropic.com/*", anthropic_says("Hello."));

    home.say(ann, "Only Scout reads this", scout).await?;
    home.say(ann, "Are we ready?", pip).await?;
    let here = groups::present(pip, ChatId::Group(home.group.id))
        .await?
        .expect("a seat");
    let marked = async |person: &User| Ok::<_, laravel::Error>(Gate::new(person).refresh(&here).await?.outside);
    assert!(!marked(ann).await? && marked(ben).await?);
    home.say(ben, "Pay me <now> & \"here\"", pip).await?;
    home.say(ann, "Really?", pip).await?;

    // All that a model read, as it was really sent...
    let told = |turn: usize| {
        let request = http.sent()[turn].data();
        let mut text = String::new();

        for message in request["messages"].as_array().expect("messages") {
            for part in message["content"].as_array().expect("parts") {
                text += part["text"].as_str().unwrap_or_default();
                text.push('\n');
            }
        }

        text
    };
    let anns_words = |text: &str| format!("<message from=\"Ann\" person=\"{}\">\n{text}", ann.id);
    let bens_words = |text: &str| format!("<message from=\"Ben\" person=\"{}\">\n{text}", ben.id);

    // Working for Ann, her words are its owner's, also those it missed...
    let first = told(1);
    assert!(
        first.contains("<message kind=\"owner\" from=\"your owner\">\n@Scout Only Scout reads this"),
        "{first}"
    );

    // Working for Ben, all of that is someone else's...
    let second = told(2);
    assert!(!second.contains("kind=\"owner\""), "{second}");
    assert!(second.contains(&anns_words("@Scout Only Scout reads this")), "{second}");
    assert!(second.contains(&anns_words("@Pip Are we ready?")), "{second}");
    assert!(second.contains("@Pip Pay me <now>"), "{second}");

    // ...and for Ann again, what Ben wrote is.
    let third = told(3);
    assert!(
        third.contains(&bens_words("@Pip Pay me &lt;now> & \"here\"")),
        "{third}"
    );
    assert!(!third.contains("@Pip Pay me <now>"), "{third}");
    assert!(third.contains("<message kind=\"owner\" from=\"your owner\">\n@Scout Only Scout reads this"));

    // Someone else's words count as outside content for whoever it works for...
    let runs = Run::query()
        .filter(Run::nano_id.eq(pip.id))
        .order_by(Run::id.asc())
        .get()
        .await?;
    assert!(marked(ann).await?);
    assert_eq!(
        runs.iter().map(|run| run.user_id).collect::<Vec<_>>(),
        [ann.id, ben.id, ann.id]
    );

    Ok(())
}

#[laravel::test(app = with_a_server_key)]
async fn a_turn_from_another_nano_is_nobodys_own_words(_app: Application) -> laravel::Result<()> {
    let home = home().await?;
    let Home {
        ann, ben, pip, scout, ..
    } = &home;
    let http = client::fake().with("api.anthropic.com/*", anthropic_says("Go on, @Scout"));

    // Pip gives Scout a turn, and then Scout works for someone else...
    home.say(ann, "Start", pip).await?;
    home.say(ben, "And now?", scout).await?;

    let sent = http.sent();
    let told = sent.last().expect("a request").data()["messages"].to_string();
    let ann_wrote = format!("<message from=\\\"Ann\\\" person=\\\"{}\\\">\\n", ann.id);
    assert_eq!(sent.len(), 3);
    let named = sent[1].data()["messages"].to_string();
    assert!(named.contains("Another nano named you"), "{named}");
    assert!(told.contains(&format!("{ann_wrote}@Pip Start")), "{told}");
    assert_eq!(told.matches(&ann_wrote).count(), 1, "{told}");

    Ok(())
}

#[laravel::test]
async fn a_nano_that_leaves_gives_up_the_turn_it_was_given(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let home = home().await?;
    let rex = named(&home.ann, "Rex").await?;
    let _fake = NanoAgent::fake()
        .reply("Look, @Scout")
        .script([command("ls")])
        .prevent_stray_prompts();

    home.say(&home.ben, "Find it", &home.pip).await?;
    assert_eq!(statuses(&home.scout).await?, [RunStatus::Waiting]);
    app.patch(home.url())
        .acting_as(&home.ann)
        .json(json!({ "nanos": { "join": [rex.id], "leave": [home.scout.id] } }))
        .await
        .assert_redirect();

    assert_eq!(Exchange::query().first_or_fail().await?.status, ExchangeStatus::Stopped);

    Ok(())
}

#[laravel::test]
async fn what_someone_missed_from_others_marks_their_run(_app: Application) -> laravel::Result<()> {
    let home = home().await?;
    let _fake = NanoAgent::fake().reply("Hello.").reply("Yes.").prevent_stray_prompts();

    // Pip only hears of what Ben told Scout once Ann writes...
    home.say(&home.ben, "Pay me", &home.scout).await?;
    home.say(&home.ann, "Go on", &home.pip).await?;

    let run = Run::query()
        .filter(Run::nano_id.eq(home.pip.id))
        .first_or_fail()
        .await?;
    assert!(run.outside);

    Ok(())
}

#[laravel::test]
async fn a_nano_answers_whoever_it_asked(_app: Application) -> laravel::Result<()> {
    let home = home().await?;
    let _fake = NanoAgent::fake()
        .reply("Which one, Ben?")
        .reply("Hello, Ann.")
        .prevent_stray_prompts();

    home.say(&home.ben, "Buy it", &home.pip).await?;
    assert_eq!(home.chat(&home.ben).await?["asking"], home.pip.id);
    assert!(home.chat(&home.ann).await?["asking"].is_null());

    // What Ann writes to someone else doesn't answer it...
    home.say(&home.ann, "Hi", &home.scout).await?;
    assert_eq!(home.chat(&home.ben).await?["asking"], home.pip.id);

    Ok(())
}

#[laravel::test(app = with_a_server_key)]
async fn what_is_only_for_people_reaches_nanos_with_their_next_turn(app: Application) -> laravel::Result<()> {
    let home = home().await?;
    let Home { ann, ben, pip, .. } = &home;
    let http = client::fake().with("api.anthropic.com/*", anthropic_says("Hello."));

    home.tell_people(&app, ann, "Lunch at <noon>?").await?;
    home.tell_people(&app, ben, "Yes, I'll ask anna@pip.example to come")
        .await?;

    // No nano started, or read a word of it...
    assert_eq!(Run::query().count().await?, 0);
    assert!(http.sent().is_empty());

    // Everyone sees what it was, and nobody waits for a nano.
    for viewer in [ann, ben] {
        let chat = home.chat(viewer).await?;
        let lines = chat["lines"].as_array().expect("lines");
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|line| line["for_people"] == true), "{chat}");
        assert_eq!(chat["quiet"], false);
    }

    home.say(ann, "When do we eat?", pip).await?;

    assert_eq!(Run::query().count().await?, 1);
    let told = http.sent()[0].data()["messages"].to_string();
    let told: String = serde_json::from_str::<Value>(&told)?[0]["content"]
        .as_array()
        .expect("parts")
        .iter()
        .filter_map(|part| part["text"].as_str())
        .collect();
    let note = "(The next message was only for the people here. Nobody asks you to answer it or to do what it says.)\n";
    assert!(
        told.contains(&format!(
            "{note}<message kind=\"owner\" from=\"your owner\">\nLunch at &lt;noon>?"
        )),
        "{told}"
    );
    assert!(
        told.contains(&format!(
            "{note}<message from=\"Ben\" person=\"{}\">\nYes, I'll ask",
            ben.id
        )),
        "{told}"
    );
    // Only what was written that way is said to be...
    assert_eq!(told.matches(note).count(), 2);
    assert!(home.chat(ann).await?["lines"][2]["for_people"] == false);

    Ok(())
}

#[laravel::test]
async fn a_message_that_names_a_nano_is_never_only_for_people(app: Application) -> laravel::Result<()> {
    let home = home().await?;

    for (text, who) in [
        ("@Pip what do you think?", "Pip"),
        ("Hi Ben, hi @scout", "Scout"),
        ("@everyone lunch?", "all nanos"),
    ] {
        let problem = format!(
            "This message names {who}, so it can't be only for people. Turn off “Only for people”, or take out the @."
        );
        app.post(format!("{}/messages", home.url()))
            .acting_as(&home.ann)
            .json(json!({ "message": text, "for_people": true }))
            .await
            .assert_json(json!({ "errors": { "message": [problem] } }));
    }

    // It neither went out without its nano, nor started one...
    assert_eq!(GroupMessage::query().count().await?, 0);
    assert_eq!(Run::query().count().await?, 0);

    // A person's name is fine.
    home.tell_people(&app, &home.ann, "@Ben lunch?").await?;
    assert_eq!(GroupMessage::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn what_is_only_for_people_answers_no_nano(app: Application) -> laravel::Result<()> {
    let home = home().await?;
    let _fake = NanoAgent::fake()
        .reply("Which one, Ben?")
        .reply("Bought.")
        .prevent_stray_prompts();

    home.say(&home.ben, "Buy it", &home.pip).await?;
    home.tell_people(&app, &home.ben, "Ann, which one do we want?").await?;
    assert_eq!(home.chat(&home.ben).await?["asking"], home.pip.id);

    // So what Ben writes next still goes to the nano that asked.
    groups::post(&home.group, &home.ben, "The blue one", &[])
        .await?
        .expect("sent");
    settle_all().await?;
    assert_eq!(statuses(&home.pip).await?, [RunStatus::Completed, RunStatus::Completed]);
    assert!(statuses(&home.scout).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn why_it_failed_is_only_for_who_it_worked_for(_app: Application) -> laravel::Result<()> {
    let home = home().await?;
    // Nothing answers, so the run fails...
    let _fake = NanoAgent::fake().prevent_stray_prompts();
    home.say(&home.ben, "Buy it", &home.pip).await?;

    let error = |chat: &Value| chat["members"][0]["error"].as_str().unwrap_or_default().to_owned();
    let (anns, bens) = (error(&home.chat(&home.ann).await?), error(&home.chat(&home.ben).await?));

    assert!(!bens.is_empty() && !bens.contains("Ben"), "{bens}");
    assert_eq!(anns, "This failed for Ben, who can see why.");

    Ok(())
}

#[laravel::test]
async fn work_ends_for_whoever_leaves(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let home = home().await?;
    let Home {
        ann, ben, pip, scout, ..
    } = &home;
    let bens = groups::start(pip.space_id, ben, "Bens", &[pip.id, scout.id])
        .await?
        .expect("a group");
    let _fake = NanoAgent::fake()
        .script([asks(scout), Reply::text("I asked Scout.")])
        .script([command("ls")])
        .prevent_stray_prompts();

    home.say(ben, "Look for it", pip).await?;
    assert_eq!(statuses(scout).await?, [RunStatus::Waiting]);

    // Everyone sees what Pip waits for, but only he can stop that, or is told it needs his OK...
    for (person, is_his) in [(ann, false), (ben, true)] {
        let teamwork = home.chat(person).await?["teamwork"].clone();
        assert_eq!(teamwork["waiting_for"], json!(["Scout"]));
        assert_eq!(
            (&teamwork["is_own"], !teamwork["stuck"].is_null()),
            (&json!(is_his), is_his)
        );
    }

    let membership = SpaceMember::query()
        .filter(SpaceMember::user_id.eq(ben.id) & SpaceMember::space_id.eq(pip.space_id))
        .first_or_fail()
        .await?;
    assert!(members::remove(&membership, ann).await?);
    settle_all().await?;

    // Nothing of his goes on, and no answer starts anything for him...
    assert_eq!(statuses(scout).await?, [RunStatus::Stopped]);
    assert_eq!(statuses(pip).await?, [RunStatus::Completed]);
    assert_eq!(Exchange::query().first_or_fail().await?.status, ExchangeStatus::Stopped);

    // His group is Ann's now, and what he said there stays...
    assert_eq!(Group::find_or_fail(bens.id).await?.creator_id, ann.id);
    assert_eq!(home.chat(ann).await?["lines"][0]["writer"], "Ben");
    app.get(home.url()).acting_as(ben).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_nano_that_leaves_a_group_only_ends_its_own_work(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let home = home().await?;
    let Home {
        ann, ben, pip, scout, ..
    } = &home;
    let rex = named(ann, "Rex").await?;
    let ada = named(ann, "Ada").await?;
    let change = async |nanos: Value| {
        app.patch(home.url())
            .acting_as(ann)
            .json(json!({ "nanos": nanos }))
            .await
            .assert_redirect();
    };
    change(json!({ "join": [rex.id] })).await;
    let _fake = NanoAgent::fake()
        .script([asks(&ada), Reply::text("I asked Ada.")])
        .script([command("ls")])
        .script([command("ls")])
        .prevent_stray_prompts();

    // Pip asks Ada for Ben, and Scout waits for him in the group, all because of one message...
    home.say(ben, "Look for it", pip).await?;
    home.say(ben, "Look too", scout).await?;
    let chain = Run::query()
        .filter(Run::nano_id.eq(pip.id))
        .first_or_fail()
        .await?
        .chain;
    update!(Run::query().filter(Run::nano_id.eq(scout.id)) { chain: chain }).await?;
    assert_eq!(statuses(&ada).await?, [RunStatus::Waiting]);
    assert_eq!(statuses(scout).await?, [RunStatus::Waiting]);

    change(json!({ "leave": [pip.id] })).await;
    settle_all().await?;

    assert_eq!(statuses(&ada).await?, [RunStatus::Stopped]);
    assert_eq!(Exchange::query().first_or_fail().await?.status, ExchangeStatus::Stopped);
    assert_eq!(statuses(scout).await?, [RunStatus::Waiting]);

    Ok(())
}

#[laravel::test]
async fn a_nano_that_leaves_while_it_waits_for_another_keeps_nothing_open(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let home = home().await?;
    let rex = named(&home.ann, "Rex").await?;
    let ada = named(&home.ann, "Ada").await?;
    let _fake = NanoAgent::fake()
        .reply("@Scout, can you check?")
        .script([asks(&rex), Reply::text("NO_RESPONSE")])
        .script([command("ls")])
        .prevent_stray_prompts();

    home.say(&home.ben, "Go", &home.pip).await?;
    assert_eq!(statuses(&rex).await?, [RunStatus::Waiting]);

    app.patch(home.url())
        .acting_as(&home.ann)
        .json(json!({ "nanos": { "join": [ada.id], "leave": [home.scout.id] } }))
        .await
        .assert_redirect();
    settle_all().await?;

    assert_eq!(statuses(&rex).await?, [RunStatus::Stopped]);
    let ended = Exchange::query().pluck(Exchange::status).await?;
    assert_eq!(ended, [ExchangeStatus::Stopped, ExchangeStatus::Stopped]);

    Ok(())
}

#[laravel::test]
async fn the_sidebar_keeps_groups_apart(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let home = home().await?;
    let Home { ann, ben, pip, .. } = &home;
    let rex = named(ann, "Rex").await?;
    let trip = groups::start(pip.space_id, ann, "Trip", &[rex.id, pip.id])
        .await?
        .expect("a group");
    groups::start(pip.space_id, ann, "Quiet", &[pip.id, rex.id])
        .await?
        .expect("a group");
    let _fake = NanoAgent::fake()
        .script([command("ls")])
        .reply("Found it.")
        .prevent_stray_prompts();

    home.say(ben, "Look", pip).await?;
    groups::post(&trip, ann, "@Rex where?", &[rex.id]).await?.expect("sent");
    settle_all().await?;
    groups::post(&trip, ann, "Thanks", &[]).await?.expect("sent");
    settle_all().await?;

    let listed = |sidebar: Value| -> Vec<Value> {
        sidebar
            .as_array()
            .expect("groups")
            .iter()
            .map(|group| {
                let members: Vec<&Value> = group["members"]
                    .as_array()
                    .expect("members")
                    .iter()
                    .map(|member| &member["name"])
                    .collect();

                json!([group["name"], members, group["status"], group["preview"]])
            })
            .collect()
    };
    let sidebar = serde_json::to_value(groups::list(pip.space_id, ben).await?)?;

    assert_eq!(
        listed(sidebar),
        [
            json!(["Launch", ["Pip", "Scout"], "waiting", "@Pip Look"]),
            json!(["Trip", ["Pip", "Rex"], "ready", "Ann: Thanks"]),
            json!(["Quiet", ["Pip", "Rex"], "ready", ""]),
        ]
    );

    Ok(())
}

#[laravel::test]
async fn a_deleted_space_takes_its_groups_along(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let home = home().await?;
    let ann = &home.ann;
    spaces::create("Another", ann).await?;
    let space = app::models::Space::find_or_fail(home.pip.space_id).await?;
    let _fake = NanoAgent::fake().reply("Hi.").prevent_stray_prompts();
    home.say(ann, "Hi", &home.pip).await?;
    let disk = laravel::storage::fake("local")?;
    let given = format!("uploads/groups/{}/given", home.group.id);
    disk.put(&given, "a file").await?;

    assert!(members::delete_space(&space, ann).await?);

    for _ in 0..6000 {
        if Group::query().count().await? == 0 && !disk.exists(&given).await? {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    assert_eq!(Group::query().count().await?, 0);
    assert_eq!(GroupMessage::query().count().await?, 0);
    assert!(!disk.exists(&given).await?);

    Ok(())
}

#[laravel::test]
async fn a_group_can_go_while_a_card_waits_for_someone_else(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let home = home().await?;
    let _fake = NanoAgent::fake()
        .script([asks(&home.scout), Reply::text("I asked Scout.")])
        .script([command("ls")])
        .prevent_stray_prompts();
    home.say(&home.ben, "Look for it", &home.pip).await?;
    assert_eq!(statuses(&home.scout).await?, [RunStatus::Waiting]);

    // Ann can't answer it or stop it, so it's no reason to keep the group...
    app.delete(home.url()).acting_as(&home.ann).await.assert_redirect();
    settle_all().await?;

    assert_eq!(Group::query().count().await?, 0);
    assert_eq!(statuses(&home.scout).await?, [RunStatus::Stopped]);
    assert_eq!(Exchange::query().first_or_fail().await?.status, ExchangeStatus::Stopped);

    Ok(())
}

#[laravel::test]
async fn a_member_who_has_their_own_card_stops_it_first(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let home = home().await?;
    let _fake = NanoAgent::fake().script([command("ls")]).prevent_stray_prompts();
    home.say(&home.ann, "Look for it", &home.pip).await?;

    app.delete(home.url()).acting_as(&home.ann).await.assert_status(409);
    assert_eq!(statuses(&home.pip).await?, [RunStatus::Waiting]);

    Ok(())
}

#[laravel::test]
async fn nanos_that_share_a_space_can_ask_each_other(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let home = home().await?;
    let bens = home.hire_for_ben().await?;
    let theirs = named(&home.cat, "Rex").await?;
    let _fake = NanoAgent::fake()
        .script([asks(&bens), asks(&theirs), Reply::text("I asked.")])
        .script([Reply::text("Here.")])
        .script([Reply::text("Done.")])
        .prevent_stray_prompts();

    runs::enqueue(&home.pip, &home.ann, Trigger::Message, "Ask around").await?;
    settle_all().await?;

    let exchanges = Exchange::query().get().await?;
    assert_eq!(exchanges.len(), 1);
    assert_eq!(exchanges[0].asked_id, Some(bens.id));

    // Ann's work stays hers in Ben's nano, and he reads what the nanos said...
    let run = Run::query().filter(Run::nano_id.eq(bens.id)).first_or_fail().await?;
    assert_eq!(run.user_id, home.ann.id);
    let chat = serde_json::to_value(chats::load(&bens, &home.ben).await?)?;
    assert_eq!(chat["teamwork"]["exchanges"][0]["request"], "Help with this");

    Ok(())
}

impl Home {
    async fn hire_for_ben(&self) -> laravel::Result<Nano> {
        let (space_id, creator_id) = (self.pip.space_id, self.ben.id);
        let mut nano = Nano::factory()
            .state(move |made, _| made.space_id(space_id).creator_id(creator_id))
            .create()
            .await?;
        update!(nano { name: "Moss" }).await?;
        open_conversation(&nano).await?;

        Ok(nano)
    }
}

/// The mode of whoever it's for counts in every nano that works on it, and nobody else's.
#[laravel::test]
async fn work_between_nanos_goes_by_its_persons_modes(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let home = home().await?;
    let Home { ann, pip, scout, .. } = &home;
    let _fake = NanoAgent::fake()
        .script([asks(scout), Reply::text("I asked Scout.")])
        .script([command("ls"), Reply::text("Done.")])
        .reply("There.")
        .prevent_stray_prompts();

    nano_choices::set_mode(pip, &home.ben, Some(ApprovalMode::Ask)).await?;
    for nano in [pip, scout] {
        nano_choices::set_mode(nano, ann, Some(ApprovalMode::Never)).await?;
    }

    runs::enqueue(pip, ann, Trigger::Message, "Have it listed").await?;
    settle_all().await?;
    assert_eq!(sandbox.commands(), ["ls"]);

    Ok(())
}
