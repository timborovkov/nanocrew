use std::time::Duration;

use app::actions::lists::{self, Entry, NewField};
use app::actions::nanos::open_conversation;
use app::actions::routines::{self, Author, Door, Saved};
use app::actions::transcripts::Transcript;
use app::actions::{chats, members, memories, nano_choices, runs, spaces, tasks};
use app::ai::NanoAgent;
use app::models::{
    ApprovalMode, CodingAgent, CodingWorkplace, FieldKind, Memory, Nano, NanoChoice, Person, Role, Routine, Run,
    RunStatus, SavedLogin, Space, SpaceMember, TaskStatus, TelegramAccount, TelegramCode, TelegramOutgoing, Trigger,
    User, When,
};
use app::services::feed::{Feed, FeedEvent};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{join, settle};
use laravel::ai::{Agent, Reply};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

#[path = "support/heard.rs"]
mod heard;

/// Ann, who owns a space with a nano, and Ben and Cat, who are in it.
struct Home {
    ann: User,
    ben: User,
    cat: User,
    nano: Nano,
}

async fn home() -> laravel::Result<Home> {
    let ann = User::factory().create().await?;
    let ben = User::factory().create().await?;
    let cat = User::factory().create().await?;
    let nano = Nano::factory().of(&ann).create().await?;
    open_conversation(&nano).await?;
    join(&ben, nano.space_id).await?;
    join(&cat, nano.space_id).await?;

    Ok(Home { ann, ben, cat, nano })
}

async fn member(user: &User, space_id: u64) -> laravel::Result<SpaceMember> {
    SpaceMember::query()
        .filter(SpaceMember::user_id.eq(user.id) & SpaceMember::space_id.eq(space_id))
        .first_or_fail()
        .await
}

async fn wait_for(what: &str, is_so: impl AsyncFn() -> laravel::Result<bool>) -> laravel::Result<()> {
    for _ in 0..6000 {
        if is_so().await? {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("{what}");
}

async fn runs_of(user: &User) -> laravel::Result<Vec<RunStatus>> {
    let runs = Run::query()
        .filter(Run::user_id.eq(user.id))
        .order_by(Run::id.asc())
        .get()
        .await?;

    Ok(runs.into_iter().map(|run| run.status).collect())
}

async fn routine(nano: &Nano, person: &User) -> laravel::Result<Routine> {
    let when: When = serde_json::from_value(json!({ "kind": "hourly", "minute": 0 }))?;

    match routines::add(nano, person, "News", "Read the news.", &when, Author::Owner).await? {
        Saved::Done(routine) => Ok(*routine),
        _ => panic!("it wasn't saved"),
    }
}

fn command(command: &str) -> Reply {
    Reply::call("run_command", json!({ "command": command }))
}

#[laravel::test]
async fn what_a_leaver_made_stays_and_what_was_theirs_goes(app: Application) -> laravel::Result<()> {
    let Home { ann, ben, nano, .. } = home().await?;
    let made = Nano::factory().of(&ben).create().await?;
    update!(Nano::query().filter(Nano::id.eq(made.id)) { space_id: nano.space_id }).await?;
    let routine = routine(&nano, &ben).await?;
    routines::make_key(&routine, &ben, &app::testing::login(), Door::Webhook).await?;
    routines::make_key(&routine, &ben, &app::testing::login(), Door::Github).await?;
    memories::save(nano.space_id, None, &ben, "Likes rye.").await?;
    for person in [&ann, &ben] {
        nano_choices::set_mode(&nano, person, Some(ApprovalMode::Never)).await?;
    }
    for person in [&ann, &ben] {
        let login = create!(SavedLogin {
            user_id: person.id,
            site: "https://example.com",
            username: "",
            encrypted_password: "",
            all_nanos: false,
            asks: true,
        })
        .await?;
        login.nanos().sync([nano.id]).await?;
        let workplace = create!(CodingWorkplace {
            user_id: person.id,
            name: "Shop",
            agent: CodingAgent::Claude,
            repository: "acme/shop",
            note: "",
            all_nanos: false,
            asks: true,
        })
        .await?;
        workplace.nanos().sync([nano.id]).await?;
    }
    spaces::open(&ben, nano.space_id).await?;

    app.delete(format!("/members/{}", member(&ben, nano.space_id).await?.id))
        .acting_as(&ben)
        .await
        .assert_redirect_to("/");

    // The nano they made is still there, for the owner...
    let made = Nano::find_or_fail(made.id).await?;
    assert_eq!((made.creator_id, made.job_by), (ann.id, Some(ben.id)));
    let memory = Memory::query().first_or_fail().await?;
    assert_eq!(memory.writer_id, ben.id);

    // Their routine waits until the owner has looked at it...
    let routine = Routine::find_or_fail(routine.id).await?;
    assert_eq!(
        (routine.user_id, routine.active, routine.next_run_at),
        (ann.id, false, None)
    );
    assert!(routine.webhook_id.is_none() && routine.github_id.is_none() && routine.is_marked());
    assert!(routine.encrypted_github_secret.is_none());

    // And their own choices are forgotten, but nobody else's...
    let choices = NanoChoice::query().pluck(NanoChoice::user_id).await?;
    assert_eq!(choices, [ann.id]);
    let logins = SavedLogin::query().with(SavedLogin::nanos).get().await?;
    assert_eq!(logins.iter().map(|login| login.nanos.len()).collect::<Vec<_>>(), [1, 0]);
    let workplaces = CodingWorkplace::query().with(CodingWorkplace::nanos).get().await?;
    assert_eq!(workplaces.iter().map(|one| one.nanos.len()).collect::<Vec<_>>(), [1, 0]);

    let ben = User::find_or_fail(ben.id).await?;
    app.get(format!("/nanos/{}", nano.id))
        .acting_as(&ben)
        .await
        .assert_not_found();
    app.get("/")
        .acting_as(&ben)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("spaces", 1)
        .has_count("crew", 0);

    Ok(())
}

#[laravel::test]
async fn everyone_keeps_a_space(app: Application) -> laravel::Result<()> {
    let Home { ben, nano, .. } = home().await?;
    let own = spaces::of(&ben)
        .await?
        .into_iter()
        .find(|space| space.id != nano.space_id)
        .expect("a space");
    Space::query().filter(Space::id.eq(own.id)).delete().await?;

    app.delete(format!("/members/{}", member(&ben, nano.space_id).await?.id))
        .acting_as(&ben)
        .await
        .assert_redirect();

    let left = spaces::of(&ben).await?;
    assert_eq!(left.len(), 1);
    assert_eq!(
        (left[0].name.clone(), left[0].role),
        (spaces::own_name(&ben.name), Role::Owner)
    );

    Ok(())
}

#[laravel::test]
async fn work_ends_for_whoever_is_removed(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let Home { ann, ben, cat, nano } = home().await?;
    for person in [&ben, &cat] {
        nano_choices::set_mode(&nano, person, Some(ApprovalMode::Never)).await?;
    }
    let _fake = NanoAgent::fake()
        .script([command("ls"), command("pwd")])
        .script([Reply::text("For Cat.")])
        .prevent_stray_prompts();
    let feed = laravel::resolve::<Feed>().await?;
    let mut bens = feed.follow(&ben).await?;

    runs::enqueue(&nano, &ben, Trigger::Message, "Look around").await?;
    wait_for("the command never started", async || {
        Ok(serde_json::to_value(chats::load(&nano, &ben).await?)?["entries"]
            .as_array()
            .is_some_and(|entries| entries.len() >= 2))
    })
    .await?;
    let started = runs::enqueue(&nano, &ben, Trigger::Message, "And then").await?;
    assert_eq!(started.status, RunStatus::Queued);
    runs::enqueue(&nano, &cat, Trigger::Message, "My turn").await?;

    app.delete(format!("/members/{}", member(&ben, nano.space_id).await?.id))
        .acting_as(&ann)
        .await
        .assert_redirect();
    settle(&nano).await?;

    // Cat was in line, and still gets an answer...
    assert_eq!(runs_of(&ben).await?, [RunStatus::Stopped; 2]);
    assert_eq!(runs_of(&cat).await?, [RunStatus::Completed]);
    assert!(!sandbox.commands().contains(&"pwd".to_owned()));

    // Ben's open page hears that he's out, and nothing after that...
    let heard = heard::so_far(&ben, &mut bens).await?;
    let out = heard.iter().position(|event| matches!(event, FeedEvent::Moved));
    assert_eq!(out, Some(heard.len() - 1), "{heard:?}");
    // Nor that a computer started there, only his own...
    let own = Nano::factory().of(&ben).create().await?;
    sandbox.start(&own.sandbox).await?;
    let next = heard::next(&mut bens).await?;
    assert!(
        matches!(next, FeedEvent::Changed { nano_id } if nano_id == own.id),
        "{next:?}"
    );
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&ben)
        .json(json!({ "message": "Hi" }))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn what_a_leaver_was_asked_never_happens(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let Home { ann, ben, cat, nano } = home().await?;
    let _fake = NanoAgent::fake()
        .script([command("rm -r .")])
        .script([Reply::text("For Cat.")])
        .prevent_stray_prompts();

    runs::enqueue(&nano, &ben, Trigger::Message, "Clean up").await?;
    settle(&nano).await?;
    let transcript = Transcript::load(&nano).await?;
    let calls: Vec<_> = transcript.pending_approvals().into_iter().map(|call| call.id).collect();
    let message = transcript.latest_reply().expect("a reply");
    runs::enqueue(&nano, &cat, Trigger::Message, "Hi").await?;

    members::remove(&member(&ben, nano.space_id).await?, &ann).await?;
    settle(&nano).await?;

    assert_eq!(runs_of(&ben).await?, [RunStatus::Stopped]);
    assert_eq!(runs_of(&cat).await?, [RunStatus::Completed]);
    app.post(format!("/nanos/{}/approvals", nano.id))
        .acting_as(&ben)
        .json(json!({ "message_id": message, "calls": calls, "approve": true }))
        .await
        .assert_not_found();
    assert!(sandbox.commands().is_empty());

    Ok(())
}

#[laravel::test]
async fn telegram_forgets_the_nanos_of_a_space_someone_is_no_longer_in(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());

    for is_deleted in [false, true] {
        let Home { ann, ben, cat, nano } = home().await?;
        let bens = Nano::factory().of(&ben).create().await?;

        for person in [&ben, &cat] {
            let chat_id = i64::try_from(person.id).expect("a small number");
            create!(TelegramAccount {
                user_id: person.id,
                telegram_id: chat_id,
                name: "@someone",
                nano_id: Some(nano.id),
                notices: true,
            })
            .await?;
            create!(TelegramCode {
                user_id: person.id,
                nano_id: nano.id,
                hash: format!("code {}", person.id),
                expires_at: laravel::now().timestamp(),
            })
            .await?;

            for nano_id in [nano.id, bens.id] {
                create!(TelegramOutgoing {
                    chat_id: chat_id,
                    method: "sendMessage",
                    body: "{}",
                    nano_id: Some(nano_id),
                })
                .await?;
            }
        }

        // The nano they chose, how many codes they have, and the nanos with something left to say...
        let left = async |person: &User| -> laravel::Result<(Option<u64>, u64, Vec<Option<u64>>)> {
            let account = TelegramAccount::query()
                .filter(TelegramAccount::user_id.eq(person.id))
                .first_or_fail()
                .await?;
            let codes = TelegramCode::query()
                .filter(TelegramCode::user_id.eq(person.id))
                .count()
                .await?;
            let unsent = TelegramOutgoing::query()
                .filter(TelegramOutgoing::chat_id.eq(account.telegram_id))
                .order_by(TelegramOutgoing::id.asc())
                .pluck(TelegramOutgoing::nano_id)
                .await?;

            Ok((account.nano_id, codes, unsent))
        };
        let all = (Some(nano.id), 1, vec![Some(nano.id), Some(bens.id)]);
        let without = (None, 0, vec![Some(bens.id)]);

        if is_deleted {
            spaces::create("Another", &ann).await?;
            let space = Space::find_or_fail(nano.space_id).await?;
            assert!(members::delete_space(&space, &ann).await?);
        } else {
            assert!(members::remove(&member(&ben, nano.space_id).await?, &ann).await?);
        }

        assert_eq!(left(&ben).await?, without);
        assert_eq!(left(&cat).await?, if is_deleted { without } else { all });
    }

    Ok(())
}

#[laravel::test]
async fn a_space_always_has_an_owner(app: Application) -> laravel::Result<()> {
    let Home { ann, ben, nano, .. } = home().await?;
    let (anns, bens) = (
        member(&ann, nano.space_id).await?.id,
        member(&ben, nano.space_id).await?.id,
    );

    app.delete(format!("/members/{anns}"))
        .acting_as(&ann)
        .await
        .assert_invalid(&["member"]);
    assert_eq!(spaces::role(&ann, nano.space_id).await?, Some(Role::Owner));

    // Members don't decide who's in it...
    app.delete(format!("/members/{anns}"))
        .acting_as(&ben)
        .await
        .assert_not_found();
    app.put(format!("/members/{bens}/owner"))
        .acting_as(&ben)
        .await
        .assert_not_found();

    app.put(format!("/members/{bens}/owner"))
        .acting_as(&ann)
        .await
        .assert_redirect();
    app.delete(format!("/members/{anns}"))
        .acting_as(&ann)
        .await
        .assert_redirect();
    assert_eq!(spaces::role(&ann, nano.space_id).await?, None);
    assert_eq!(Nano::find_or_fail(nano.id).await?.creator_id, ben.id);

    Ok(())
}

#[laravel::test]
async fn people_have_as_many_spaces_as_they_like(app: Application) -> laravel::Result<()> {
    let ann = User::factory().create().await?;
    let first = spaces::current(&ann).await?.id;

    app.post("/spaces")
        .acting_as(&ann)
        .json(json!({ "name": "Work" }))
        .await
        .assert_redirect_to("/");
    let ann = User::find_or_fail(ann.id).await?;
    let work = spaces::current(&ann).await?;
    assert_eq!((work.name.as_str(), work.role), ("Work", Role::Owner));
    assert_ne!(work.id, first);

    app.patch(format!("/spaces/{}", work.id))
        .acting_as(&ann)
        .json(json!({ "name": "Office" }))
        .await
        .assert_redirect();
    app.post(format!("/spaces/{first}/open"))
        .acting_as(&ann)
        .await
        .assert_redirect();
    let ann = User::find_or_fail(ann.id).await?;
    app.get("/settings/space")
        .acting_as(&ann)
        .await
        .assert_inertia()
        .equals("space.id", first)
        .equals("spaces.1.name", "Office")
        .has_count("members", 1);

    Ok(())
}

#[laravel::test]
async fn deleting_a_space_leaves_nothing_behind(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let Home { ann, ben, nano, .. } = home().await?;
    let other = Nano::factory().of(&ben).create().await?;
    open_conversation(&other).await?;
    let _fake = NanoAgent::fake().script([command("ls")]).prevent_stray_prompts();
    runs::enqueue(&nano, &ben, Trigger::Message, "Look around").await?;
    settle(&nano).await?;
    routine(&nano, &ben).await?;
    memories::save(nano.space_id, None, &ben, "Likes rye.").await?;
    memories::save(nano.space_id, Some(nano.id), &ben, "Likes oats.").await?;
    let what = NewField {
        name: "What".to_owned(),
        kind: FieldKind::Text,
        choices: Vec::new(),
        currency: None,
        list: None,
    };
    let list = lists::make(nano.space_id, &ben, "Chores", vec![what])
        .await?
        .expect("a list");
    let entry = Entry {
        seen: None,
        values: [("f1".to_owned(), "Dishes".to_owned())].into(),
    };
    lists::save(&list, &ben, vec![entry]).await?.expect("it's fine");
    let task = tasks::add(nano.space_id, &ben, "Sweep", TaskStatus::Todo, None, None)
        .await?
        .expect("a task");
    tasks::comment(&task, &ben, "Today.", None).await?.expect("a comment");
    let space = Space::find_or_fail(nano.space_id).await?;
    let url = format!("/spaces/{}", space.id);
    let named = json!({ "name": space.name });

    app.delete(&url)
        .acting_as(&ben)
        .json(named.clone())
        .await
        .assert_not_found();
    app.delete(&url)
        .acting_as(&ann)
        .json(json!({ "name": "Something else" }))
        .await
        .assert_invalid(&["name"]);

    // It's the only one Ann has...
    if spaces::of(&ann).await?.len() == 1 {
        app.delete(&url)
            .acting_as(&ann)
            .json(named.clone())
            .await
            .assert_invalid(&["name"]);
        spaces::create("Work", &ann).await?;
    }

    app.delete(&url)
        .acting_as(&ann)
        .json(named)
        .await
        .assert_redirect_to("/");
    app.get(format!("/nanos/{}", nano.id))
        .acting_as(&ann)
        .await
        .assert_not_found();

    wait_for("the space never went away", async || {
        Ok(Space::find(space.id).await?.is_none())
    })
    .await?;
    assert_eq!(Nano::query().pluck(Nano::id).await?, [other.id]);
    for (table, left) in [
        ("memories", 0),
        ("lists", 0),
        ("records", 0),
        ("tasks", 0),
        ("task_comments", 0),
        ("task_changes", 0),
        ("routines", 0),
        ("runs", 0),
        ("agent_conversation_messages", 0),
        ("agent_conversations", 1),
    ] {
        assert_eq!(db::table(table).count().await?, left, "{table}");
    }
    assert!(sandbox.commands().is_empty());

    Ok(())
}

#[laravel::test]
async fn a_deletion_that_was_cut_off_is_finished_later(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let Home { ann, ben, nano, .. } = home().await?;
    memories::save(nano.space_id, None, &ben, "Likes rye.").await?;

    // As a crash leaves it, right after someone said yes...
    update!(Space::query().filter(Space::id.eq(nano.space_id)) { deleted_at: Some(laravel::now().timestamp()) })
        .await?;
    let clear = async || {
        members::clear_deleted(
            laravel::resolve::<Runner>().await?,
            laravel::resolve::<Sandbox>().await?,
        )
        .await
    };

    // A nano that's still busy waits for the next time...
    let busy = laravel::resolve::<Runner>().await?.reserve(nano.id);
    clear().await?;
    assert!(Nano::find(nano.id).await?.is_some());
    assert_eq!(spaces::role(&ann, nano.space_id).await?, None);

    drop(busy);
    clear().await?;
    assert!(Space::find(nano.space_id).await?.is_none());
    assert_eq!(Nano::query().count().await? + Memory::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_sidebar_only_asks_the_one_who_can_answer(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let Home { ann, ben, nano, .. } = home().await?;
    let _fake = NanoAgent::fake().script([command("ls")]).prevent_stray_prompts();
    runs::enqueue(&nano, &ben, Trigger::Message, "Look around").await?;
    settle(&nano).await?;

    for (person, status) in [(&ann, "ready"), (&ben, "waiting")] {
        app.get(format!("/nanos/{}", nano.id))
            .acting_as(person)
            .await
            .assert_inertia()
            .equals("crew.0.status", status);
    }
    assert_eq!(Person::from(&Run::query().first_or_fail().await?), Person::from(&ben));

    Ok(())
}

#[laravel::test]
async fn a_leavers_card_goes_and_others_keep_theirs(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let Home { ann, ben, cat, nano } = home().await?;
    let _fake = NanoAgent::fake()
        .script([command("ls /bens")])
        .script([command("ls /cats")])
        .reply("For Cat.")
        .prevent_stray_prompts();

    for person in [&ben, &cat] {
        runs::enqueue(&nano, person, Trigger::Message, "Look").await?;
        settle(&nano).await?;
    }
    let cards = async || -> laravel::Result<Value> {
        Ok(serde_json::to_value(chats::load(&nano, &cat).await?)?["cards"].clone())
    };
    assert_eq!(cards().await?.as_array().map(Vec::len), Some(2));

    members::remove(&member(&ben, nano.space_id).await?, &ann).await?;
    settle(&nano).await?;

    let left = cards().await?;
    assert_eq!(left.as_array().map(Vec::len), Some(1));
    assert_eq!(left[0]["questions"][0]["arguments"]["command"], "ls /cats");
    assert_eq!(runs_of(&ben).await?, [RunStatus::Stopped]);

    app.post(format!("/nanos/{}/approvals", nano.id))
        .acting_as(&cat)
        .json(json!({
            "message_id": left[0]["message_id"],
            "calls": [left[0]["questions"][0]["id"]],
            "approve": true,
        }))
        .await
        .assert_redirect();
    settle(&nano).await?;
    assert_eq!(sandbox.commands(), ["ls /cats"]);
    assert_eq!(runs_of(&cat).await?, [RunStatus::Completed]);

    Ok(())
}
