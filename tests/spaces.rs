use std::time::Duration;

use app::actions::marks::Mark;
use app::actions::nanos::open_conversation;
use app::actions::{chats, group_chats, groups, members, memories, pages, spaces};
use app::ai::NanoAgent;
use app::models::{
    ApprovalMode, GithubEvent, Group, Memory, Nano, NanoChoice, Notify, Outcome, Page, PageKind, Pin, Pinned, Role,
    Routine, Run, RunStatus, Space, SpaceMember, Subagent, User,
};
use app::services::feed::{Feed, FeedEvent};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::join;
use laravel::ai::Agent;
use laravel::db::{self, FromRow, col, values};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tokio::time::timeout;

use heard::IN_TIME;

#[path = "support/heard.rs"]
mod heard;

/// Ann with a nano, Ben who's in the same space, and Cat who isn't.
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

    Ok(Home { ann, ben, cat, nano })
}

#[laravel::test]
async fn everyone_starts_with_a_space_of_their_own(app: Application) -> laravel::Result<()> {
    app.post("/register")
        .form(json!({ "name": "Ann", "email": "ann@home.test", "password": "a-long-password" }))
        .await
        .assert_redirect();

    let ann = User::query().first_or_fail().await?;
    let spaces = spaces::of(&ann).await?;

    assert_eq!(spaces.len(), 1);
    assert_eq!((spaces[0].name.as_str(), spaces[0].role), ("Ann's space", Role::Owner));
    assert_eq!(spaces::current(&ann).await?.id, spaces[0].id);

    Ok(())
}

#[laravel::test]
async fn members_share_a_nano_and_nobody_else_sees_it(app: Application) -> laravel::Result<()> {
    let Home { ann, ben, cat, nano } = home().await?;
    let url = format!("/nanos/{}", nano.id);

    for member in [&ann, &ben] {
        app.get(&url)
            .acting_as(member)
            .await
            .assert_ok()
            .assert_inertia()
            .has_count("crew", 1)
            .equals("space.id", nano.space_id);
    }

    app.get(&url).acting_as(&cat).await.assert_not_found();
    app.get("/")
        .acting_as(&cat)
        .await
        .assert_inertia()
        .has_count("crew", 0)
        .has_count("spaces", 1);

    // What the browser keeps for going back is unreadable once they log out...
    let page = app.get(&url).acting_as(&ann).await;
    assert!(page.text().contains(r#""encryptHistory":true"#));
    // ...but not on a plain http address, where browsers can't do it and would show nothing at all.
    let page = app.get(&url).header("Sec-Fetch-Site", "").acting_as(&ann).await;
    assert!(!page.text().contains(r#""encryptHistory":true"#));
    page.assert_inertia().equals("userId", ann.id);

    // Nor once the space is on its way out...
    update!(Space::query().filter(Space::id.eq(nano.space_id)) { deleted_at: Some(laravel::now().timestamp()) })
        .await?;
    app.get(&url).acting_as(&ben).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_page_shows_one_space_at_a_time(app: Application) -> laravel::Result<()> {
    let Home { ben, nano, .. } = home().await?;
    let own = Nano::factory().of(&ben).create().await?;
    memories::save(nano.space_id, None, &ben, "Lives in Turku.").await?;

    // The one they opened last...
    app.get("/")
        .acting_as(&ben)
        .await
        .assert_inertia()
        .equals("crew.0.id", own.id)
        .has_count("crew", 1);
    app.get(format!("/nanos/{}", nano.id)).acting_as(&ben).await.assert_ok();

    let ben = User::find_or_fail(ben.id).await?;
    app.get("/settings/memory")
        .acting_as(&ben)
        .await
        .assert_inertia()
        .equals("space.id", nano.space_id)
        .equals("crew.0.id", nano.id)
        .has_count("crew", 1)
        .has_count("memories", 1);

    // An older tab still shows its own...
    app.get(format!("/nanos/{}", own.id))
        .acting_as(&ben)
        .await
        .assert_inertia()
        .equals("crew.0.id", own.id)
        .has_count("crew", 1);

    Ok(())
}

#[laravel::test]
async fn nothing_is_added_to_a_space_from_outside(app: Application) -> laravel::Result<()> {
    let Home { ben, cat, nano, .. } = home().await?;
    let space = nano.space_id;

    for (person, works) in [(&cat, false), (&ben, true)] {
        let nanos = app
            .post("/nanos")
            .acting_as(person)
            .json(json!({ "space_id": space, "name": "Dot" }))
            .await;
        let memories = app
            .post(format!("/spaces/{space}/memories"))
            .acting_as(person)
            .json(json!({ "text": "Likes oats." }))
            .await;

        if works {
            nanos.assert_redirect();
            memories.assert_redirect();
        } else {
            nanos.assert_not_found();
            memories.assert_not_found();
            assert_eq!(Nano::query().count().await?, 1);
            assert_eq!(Memory::query().count().await?, 0);
        }
    }

    let dot = Nano::query().filter(Nano::name.eq("Dot")).first_or_fail().await?;
    assert_eq!(
        (dot.space_id, dot.creator_id, dot.job_by),
        (space, ben.id, Some(ben.id))
    );

    Ok(())
}

#[laravel::test]
async fn only_members_hear_about_a_nano(_app: Application) -> laravel::Result<()> {
    let Home { ann, ben, cat, nano } = home().await?;
    let feed = laravel::resolve::<Feed>().await?;

    let mut anns = feed.follow(&ann).await?;
    let mut bens = feed.follow(&ben).await?;
    let mut cats = feed.follow(&cat).await?;

    feed.changed(&nano);
    heard::next(&mut anns).await?;
    heard::next(&mut bens).await?;
    assert!(heard::so_far(&cat, &mut cats).await?.is_empty());

    // Someone who leaves hears nothing more, also on a stream that was open before...
    SpaceMember::query()
        .filter(SpaceMember::user_id.eq(ben.id) & SpaceMember::space_id.eq(nano.space_id))
        .delete()
        .await?;
    feed.moved(&ben);
    feed.changed(&nano);
    assert!(matches!(heard::next(&mut bens).await?, FeedEvent::Moved));
    assert!(heard::so_far(&ben, &mut bens).await?.is_empty());
    heard::next(&mut anns).await?;

    // What's only one person's stays with them...
    feed.person_changed(&cat);
    heard::next(&mut cats).await?;
    assert!(heard::so_far(&ann, &mut anns).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn what_stays_open_ends_when_someone_leaves(_app: Application) -> laravel::Result<()> {
    let Home { ann, ben, nano, .. } = home().await?;
    let mut left = Box::pin(spaces::until_they_leave(&ben, nano.space_id));
    let wait = Duration::from_millis(100);

    // It only listens once it's waited for...
    assert!(timeout(wait, &mut left).await.is_err());
    laravel::resolve::<Feed>().await?.moved(&ben);
    assert!(timeout(wait, &mut left).await.is_err());

    let membership = SpaceMember::query()
        .filter(SpaceMember::user_id.eq(ben.id) & SpaceMember::space_id.eq(nano.space_id))
        .first_or_fail()
        .await?;
    assert!(members::remove(&membership, &ann).await?);
    timeout(IN_TIME, &mut left).await.expect("it ended")?;

    // Someone who wasn't there to begin with doesn't wait...
    timeout(IN_TIME, spaces::until_they_leave(&ben, nano.space_id))
        .await
        .expect("it ended")
}

#[laravel::test]
async fn a_page_that_fell_behind_still_loses_what_it_may_not_hear(_app: Application) -> laravel::Result<()> {
    let Home { ann, ben, nano, .. } = home().await?;
    let feed = laravel::resolve::<Feed>().await?;
    let mut bens = feed.follow(&ben).await?;

    SpaceMember::query()
        .filter(SpaceMember::user_id.eq(ben.id) & SpaceMember::space_id.eq(nano.space_id))
        .delete()
        .await?;
    feed.moved(&ben);

    // More than it can hold, so the news that he left is lost...
    for _ in 0..5_000 {
        feed.person_changed(&ann);
    }

    assert!(matches!(heard::next(&mut bens).await?, FeedEvent::Connected));
    heard::so_far(&ben, &mut bens).await?;

    feed.changed(&nano);
    assert!(heard::so_far(&ben, &mut bens).await?.is_empty());

    Ok(())
}

#[derive(FromRow)]
struct OldMemory {
    id: u64,
    user_id: u64,
    nano_id: Option<u64>,
    author_id: Option<u64>,
    by_owner: bool,
    text: String,
}

/// A database made by the version before spaces, with three people, four nanos and all they had.
#[laravel::test(app = with_an_old_database)]
async fn nothing_is_lost_when_nanos_move_into_spaces(app: Application) -> laravel::Result<()> {
    fill(&[BEFORE_SPACES]).await?;

    move_into_spaces(
        &app,
        &[
            (2, 3, Some(ApprovalMode::Never), Some(1), None),
            (5, 4, None, Some(2), None),
            (5, 8, Some(ApprovalMode::Auto), None, None),
        ],
    )
    .await
}

/// The same, after Telegram and notifications came, with one run that waits for an answer and two in
/// the queue.
#[laravel::test(app = with_a_later_database)]
async fn work_goes_on_after_nanos_move_into_spaces(app: Application) -> laravel::Result<()> {
    fill(&[BEFORE_SPACES, include_str!("fixtures/before-spaces-later.sql")]).await?;
    let tables = [
        "skills",
        "skill_files",
        "nano_skill",
        "pages",
        "page_revisions",
        "page_pictures",
        "telegram_accounts",
        "message_requests",
        "telegram_cards",
        "telegram_outgoing",
        "push_subscriptions",
        "push_messages",
    ];

    move_into_spaces(
        &app,
        &[
            (2, 3, Some(ApprovalMode::Never), Some(1), Some(Notify::Questions)),
            (5, 4, None, Some(2), None),
            (2, 6, None, None, Some(Notify::Nothing)),
            (5, 8, Some(ApprovalMode::Auto), None, None),
        ],
    )
    .await?;

    for table in tables {
        assert_eq!(db::table(table).count().await?, 1, "{table}");
    }

    let ben = User::find_or_fail(5).await?;
    let nano = Nano::find_or_fail(8).await?;

    // The page is still Ben's, and its link still works...
    app.get("/pages/1").acting_as(&ben).await.assert_ok();
    app.get("/pages/1")
        .acting_as(&User::find_or_fail(2).await?)
        .await
        .assert_not_found();
    app.get(format!("/p/{}", "k".repeat(43))).await.assert_ok();

    let mut people = Vec::new();

    for id in [13, 14, 15] {
        let run = Run::find_or_fail(id).await?;
        people.push((run.user_id, run.status));
    }

    assert_eq!(
        people,
        [(5, RunStatus::Waiting), (5, RunStatus::Queued), (2, RunStatus::Queued)]
    );

    // Ben's answer still counts, and then what he sent after it has its turn...
    let sandbox = app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake()
        .reply("Here.")
        .reply("That was all.")
        .prevent_stray_prompts();
    app.post("/nanos/8/approvals")
        .acting_as(&ben)
        .json(json!({ "message_id": 30, "calls": ["call-13"], "approve": true }))
        .await
        .assert_redirect();

    let runner = laravel::resolve::<Runner>().await?;
    for _ in 0..500 {
        if !runner.is_active(nano.id) {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    assert_eq!(sandbox.commands(), ["pwd"]);
    for id in [13, 14] {
        assert_eq!(Run::find_or_fail(id).await?.status, RunStatus::Completed);
    }

    Ok(())
}

/// An install that already chooses where computers run, so what puts it in spaces comes late.
#[laravel::test(app = with_a_database_with_places)]
async fn spaces_can_come_after_newer_changes(app: Application) -> laravel::Result<()> {
    fill(&[
        include_str!("fixtures/before-spaces-groups.sql"),
        include_str!("fixtures/before-spaces-places.sql"),
        include_str!("fixtures/before-spaces-routines.sql"),
    ])
    .await?;
    let routines = async || {
        db::table("routines")
            .select((
                "id",
                "user_id",
                "timers",
                "github_id",
                "encrypted_github_secret",
                "only_when",
            ))
            .order_by(col("id").asc())
            .get::<(u64, u64, String, String, String, String)>()
            .await
    };
    let planned = routines().await?;
    assert!(planned.iter().any(|(_, _, timers, ..)| timers != "[]"));
    let places = async || {
        db::table("computers")
            .select(("sandbox", "place"))
            .order_by(col("id").asc())
            .get::<(String, String)>()
            .await
    };
    let before = places().await?;
    assert!(!before.is_empty());

    move_into_spaces(
        &app,
        &[
            (2, 3, Some(ApprovalMode::Never), Some(1), Some(Notify::Questions)),
            (5, 4, None, Some(2), None),
            (2, 6, None, None, Some(Notify::Nothing)),
            (5, 8, Some(ApprovalMode::Auto), None, None),
        ],
    )
    .await?;

    assert_eq!(places().await?, before);
    assert_eq!(routines().await?, planned);

    for table in ["github_deliveries", "skipped_events"] {
        assert_eq!(
            db::table(table).count().await?,
            u64::try_from(planned.len())?,
            "{table}"
        );
    }

    let started: Vec<Option<u64>> = db::table("github_deliveries").pluck("run_id").await?;
    assert!(started.iter().all(Option::is_some));

    for routine in Routine::query().get().await? {
        assert_eq!(routine.timers.first(), routine.next_run_at);
        assert!(routine.github_events.0.contains(&GithubEvent::Issues));
    }

    Ok(())
}

/// The same with groups, and with work that one nano did for another.
#[laravel::test(app = with_a_database_with_groups)]
async fn groups_move_to_where_their_nanos_are(app: Application) -> laravel::Result<()> {
    fill(&[include_str!("fixtures/before-spaces-groups.sql")]).await?;
    db::query!("INSERT INTO approval_rules (user_id, kind, value, effect) VALUES (2, 'tool', 'split_off', 'block')")
        .insert()
        .await?;
    let tables = ["groups", "seats", "group_messages", "exchanges"];
    let mut before = Vec::new();

    for table in tables {
        before.push(db::table(table).count().await?);
    }

    move_into_spaces(
        &app,
        &[
            (2, 3, Some(ApprovalMode::Never), Some(1), Some(Notify::Questions)),
            (5, 4, None, Some(2), None),
            (2, 6, None, None, Some(Notify::Nothing)),
            (5, 8, Some(ApprovalMode::Auto), None, None),
        ],
    )
    .await?;

    let mut after = Vec::new();

    for table in tables {
        after.push(db::table(table).count().await?);
    }

    assert_eq!(after, before);
    assert_eq!(before, [2, 4, 3, 1]);

    // What a helper did is still there as a subagent's, and so is the rule about them...
    let old = Subagent::find_or_fail(1).await?;
    let run = Run::find_or_fail(20).await?;
    assert_eq!(
        (old.nano_id, old.user_id, old.run_id),
        (run.nano_id, run.user_id, Some(20))
    );
    assert_eq!((old.call_id.as_str(), old.task.as_str()), ("call-1", "Look"));
    assert_eq!(
        (old.outcome, old.result.as_deref()),
        (Some(Outcome::Done), Some("Found"))
    );
    let mark = old.mark.expect("a mark").0;
    assert!(!mark.is_empty());
    assert_eq!(mark, Mark::default().and_since(old.ended_at.expect("an end")));
    let rules: Vec<String> = db::table("approval_rules")
        .filter(col("user_id").eq(2))
        .pluck("value")
        .await?;
    assert_eq!(rules, ["run_command", "start_subagent"]);
    assert_eq!(Nano::find_or_fail(8).await?.introduction_by, Some(5));

    let (ann, ben) = (User::find_or_fail(2).await?, User::find_or_fail(5).await?);

    // An artifact was pinned for everyone in its space, and is now for whoever hired its nano...
    let pins = Pin::query().get().await?;
    assert_eq!(
        pins.iter().map(|pin| (pin.user_id, pin.what())).collect::<Vec<_>>(),
        [(ben.id, Some(Pinned::Page(1)))]
    );

    for (id, owner, other) in [(3, &ben, &ann), (4, &ann, &ben)] {
        let group = Group::find_or_fail(id).await?;
        assert_eq!((group.creator_id, group.name_by), (owner.id, Some(owner.id)));
        assert_eq!(group.space_id, spaces::of(owner).await?[0].id);

        let url = format!("/groups/{id}");
        app.get(&url).acting_as(owner).await.assert_ok();
        app.get(&url).acting_as(other).await.assert_not_found();
    }

    // What he wrote is still his own, and nobody else's words...
    let chat = serde_json::to_value(group_chats::load(&Group::find_or_fail(3).await?, &ben).await?)?;
    let texts: Vec<_> = chat["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .filter(|line| line["kind"] == "said")
        .map(|line| (line["text"].as_str().unwrap_or_default(), line["writer"].is_null()))
        .collect();
    assert_eq!(texts, [("Where is it?", true), ("In the attic.", true)]);

    Ok(())
}

type Chosen = (u64, u64, Option<ApprovalMode>, Option<u64>, Option<Notify>);

const BEFORE_SPACES: &str = include_str!("fixtures/before-spaces.sql");

async fn page_by(nano: &Nano) -> laravel::Result<Page> {
    let sandbox = Sandbox::fake();

    pages::make_source(
        nano,
        &sandbox,
        PageKind::Document,
        None,
        "Trip",
        "By train.".to_owned(),
        false,
    )
    .await
}

async fn fill(statements: &[&'static str]) -> laravel::Result<()> {
    db::default_connection()?
        .schema()
        .without_foreign_key_constraints(async |tx| {
            for sql in statements {
                tx.query(*sql).unprepared().await?;
            }

            Ok(())
        })
        .await
}

/// Migrate a filled database, and check that everything is still there and with the right person.
async fn move_into_spaces(app: &Application, chosen: &[Chosen]) -> laravel::Result<()> {
    let before = counts().await?;
    let computers = names_of_computers().await?;
    let owners: Vec<(u64, u64, String, String)> = db::table("nanos")
        .select(("id", "user_id", "name", "job"))
        .order_by(col("id").asc())
        .get()
        .await?;
    let kept: Vec<OldMemory> = db::table("memories")
        .select(("id", "user_id", "nano_id", "author_id", "by_owner", "text"))
        .order_by(col("id").asc())
        .get()
        .await?;

    app.command("migrate --force").await.assert_successful();

    assert_eq!(counts().await?, before);
    assert_eq!(names_of_computers().await?, computers);
    assert_eq!(broken_references().await?, 0);

    // Everyone has a space, also Kim, who never had a nano...
    let ann = User::find_or_fail(2).await?;
    let ben = User::find_or_fail(5).await?;
    let kim = User::find_or_fail(9).await?;
    assert_eq!(Space::query().count().await?, 3);
    for (person, name) in [
        (&ann, "Ann's space"),
        (&ben, "Ben O'Neil's space"),
        (&kim, "Kim's space"),
    ] {
        let spaces = spaces::of(person).await?;
        assert_eq!(spaces.len(), 1);
        assert_eq!((spaces[0].name.as_str(), spaces[0].role), (name, Role::Owner));
    }

    // Each nano and memory is where its person is, and says what it said...
    for (id, user_id, name, job) in owners {
        let nano = Nano::find_or_fail(id).await?;
        assert_eq!(nano.creator_id, user_id);
        assert_eq!([nano.name_by, nano.role_by, nano.job_by], [Some(user_id); 3]);
        assert_eq!((nano.name, nano.job), (name, job));
        // By its name in the old database, and as it is since...
        assert_eq!(nano.color, "#e0643c");
        assert_eq!(
            nano.space_id,
            spaces::of(&User::find_or_fail(user_id).await?).await?[0].id
        );
    }
    for old in kept {
        let memory = Memory::find_or_fail(old.id).await?;
        assert_eq!(memory.writer_id, old.user_id);
        assert_eq!(
            memory.space_id,
            spaces::of(&User::find_or_fail(old.user_id).await?).await?[0].id
        );
        assert_eq!(
            (memory.nano_id, memory.author_id, memory.by_owner, memory.text),
            (old.nano_id, old.author_id, old.by_owner, old.text)
        );
    }

    // What someone set for a nano is now their own choice...
    let mut choices = Vec::new();
    for choice in NanoChoice::query().order_by(NanoChoice::nano_id.asc()).get().await? {
        choices.push((
            choice.user_id,
            choice.nano_id,
            choice.approval_mode,
            choice.model_connection_id,
            choice.notify,
        ));
    }
    assert_eq!(choices, chosen);

    // Every run is its owner's, and every old chat still opens, for its owner alone...
    let strays = db::query!(
        "SELECT COUNT(*) FROM runs JOIN nanos ON nanos.id = runs.nano_id WHERE runs.user_id != nanos.creator_id"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(strays, Some(0));
    assert!(
        db::table("runs")
            .update(values! { user_id: None::<u64> })
            .await
            .is_err()
    );

    // The oldest messages don't say which run they were for, so they say who wrote them...
    let unsigned = db::query!(
        "SELECT COUNT(*) FROM agent_conversation_messages
         WHERE json_extract(meta, '$.run_id') IS NULL AND json_extract(meta, '$.user_id') IS NULL"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(unsigned, Some(0));

    for nano in Nano::query().get().await? {
        let chat = serde_json::to_value(chats::load(&nano, app::testing::owner(&nano).await?).await?)?.to_string();
        assert!(
            chat.contains("What's here?") && chat.contains("note.txt") && chat.contains("Done."),
            "{chat}"
        );

        for person in [&ann, &ben, &kim] {
            let page = app.get(format!("/nanos/{}", nano.id)).acting_as(person).await;

            if person.id == nano.creator_id {
                page.assert_ok();
            } else {
                page.assert_not_found();
            }
        }
    }

    Ok(())
}

fn with_an_old_database() -> Application {
    with_database("before-spaces.sqlite")
}

fn with_a_later_database() -> Application {
    with_database("before-spaces-later.sqlite")
}

fn with_a_database_with_groups() -> Application {
    with_database("before-spaces-groups.sqlite")
}

fn with_a_database_with_places() -> Application {
    with_database("before-spaces-places.sqlite")
}

fn with_database(name: &str) -> Application {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::File::create(&path).expect("an empty file");

    app::testing::configure_without_database()
        .with_env("DATABASE_URL", format!("sqlite:{}", path.display()))
        .create()
}

async fn counts() -> laravel::Result<Vec<(&'static str, u64)>> {
    let mut counts = Vec::new();

    for table in [
        "agent_conversation_messages",
        "agent_conversations",
        "approval_rules",
        "mcp_server_nano",
        "mcp_servers",
        "mcp_tools",
        "memories",
        "model_connections",
        "nanos",
        "retired_slugs",
        "routines",
        "runs",
        "screenshots",
        "unread_tools",
        "uploads",
        "usage_records",
        "users",
        "webhook_deliveries",
    ] {
        let count = db::table(table).count().await?;
        assert!(count > 0, "the old database has something in {table}");
        counts.push((table, count));
    }

    Ok(counts)
}

/// The computers of nanos and deleted nanos, wherever this version writes them down.
async fn names_of_computers() -> laravel::Result<Vec<String>> {
    let is_old = db::default_connection()?
        .schema()
        .has_table("leftover_computers")
        .await?;
    let made = if is_old { "leftover_computers" } else { "computers" };
    let mut names: Vec<String> = db::table("nanos").pluck("sandbox").await?;
    names.extend(db::table(made).pluck::<String>("sandbox").await?);
    names.sort();
    names.dedup();

    Ok(names)
}

async fn broken_references() -> laravel::Result<i64> {
    let broken = db::query!("SELECT COUNT(*) FROM pragma_foreign_key_check")
        .scalar::<i64>()
        .await?;

    Ok(broken.unwrap_or_default())
}

#[laravel::test]
async fn a_pin_is_only_for_whoever_set_it(app: Application) -> laravel::Result<()> {
    let ann = User::factory().create().await?;
    let ben = User::factory().create().await?;
    let nano = Nano::factory().of(&ann).create().await?;
    let other = Nano::factory().of(&ann).create().await?;
    join(&ben, nano.space_id).await?;
    open_conversation(&nano).await?;
    let page = page_by(&nano).await?;
    let group = groups::start(nano.space_id, &ann, "Shop", &[nano.id, other.id])
        .await?
        .expect("a group");

    for path in [
        format!("/groups/{}/pin", group.id),
        format!("/nanos/{}/pin", other.id),
        // Once more changes nothing...
        format!("/groups/{}/pin", group.id),
        format!("/pages/{}/pin", page.id),
        format!("/pages/{}/pin", page.id),
    ] {
        app.post(path).acting_as(&ben).await.assert_redirect();
    }

    let pins = Pin::query().order_by(Pin::id.asc()).get().await?;
    assert_eq!(pins.len(), 3);

    app.get(format!("/groups/{}", group.id))
        .acting_as(&ben)
        .await
        .assert_inertia()
        .equals("groups.0.pinned", pins[0].position)
        .equals("crew.0.pinned", Value::Null)
        .equals("crew.1.pinned", pins[1].position)
        .equals("pinnedPages.0.id", page.id)
        .equals("pinnedPages.0.nano", nano.name.clone())
        .equals("pinnedPages.0.pinned", pins[2].position);
    app.get(format!("/groups/{}", group.id))
        .acting_as(&ann)
        .await
        .assert_inertia()
        .equals("groups.0.pinned", Value::Null)
        .equals("crew.1.pinned", Value::Null)
        .equals("pinnedPages", json!([]));

    // Nobody else can take it away...
    app.delete(format!("/nanos/{}/pin", other.id))
        .acting_as(&ann)
        .await
        .assert_redirect();
    app.delete(format!("/pages/{}/pin", page.id))
        .acting_as(&ann)
        .await
        .assert_redirect();
    assert_eq!(Pin::query().count().await?, 3);

    // An artifact still opens when its nano is archived, so its row stays...
    let group_page = format!("/groups/{}", group.id);
    app.post(format!("/nanos/{}/archive", nano.id))
        .acting_as(&ann)
        .await
        .assert_redirect();
    app.get(&group_page)
        .acting_as(&ben)
        .await
        .assert_inertia()
        .equals("pinnedPages.0.id", page.id);
    app.delete(format!("/nanos/{}/archive", nano.id))
        .acting_as(&ann)
        .await
        .assert_redirect();

    // Only those of the space that's open...
    let elsewhere = spaces::create("Elsewhere", &ben).await?;
    app.get(format!("/spaces/{}/tasks", elsewhere.id))
        .acting_as(&ben)
        .await
        .assert_inertia()
        .equals("pinnedPages", json!([]));

    app.delete(format!("/nanos/{}/pin", other.id))
        .acting_as(&ben)
        .await
        .assert_redirect();
    app.post(format!("/nanos/{}/pin", nano.id))
        .acting_as(&ben)
        .await
        .assert_redirect();
    app.post(format!("/nanos/{}/pin", nano.id))
        .acting_as(&ann)
        .await
        .assert_redirect();

    // Whoever leaves takes their pins along, of groups too...
    let member = SpaceMember::query()
        .filter(SpaceMember::user_id.eq(ben.id) & SpaceMember::space_id.eq(nano.space_id))
        .first_or_fail()
        .await?;
    app.delete(format!("/members/{}", member.id))
        .acting_as(&ben)
        .await
        .assert_redirect();
    assert_eq!(Pin::query().pluck(Pin::user_id).await?, [ann.id]);

    Ok(())
}

#[laravel::test]
async fn people_put_their_pins_in_order(app: Application) -> laravel::Result<()> {
    let ann = User::factory().create().await?;
    let ben = User::factory().create().await?;
    let nano = Nano::factory().of(&ann).create().await?;
    let other = Nano::factory().of(&ann).create().await?;
    join(&ben, nano.space_id).await?;
    let group = groups::start(nano.space_id, &ann, "Shop", &[nano.id, other.id])
        .await?
        .expect("a group");
    open_conversation(&nano).await?;
    let page = page_by(&nano).await?;
    let trip = format!("/pages/{}/pin", page.id);
    let [first, second, shop] = [
        format!("/nanos/{}/pin", nano.id),
        format!("/nanos/{}/pin", other.id),
        format!("/groups/{}/pin", group.id),
    ];
    let order = async |user: &User| {
        Pin::query()
            .filter(Pin::user_id.eq(user.id))
            .order_by(Pin::position.asc())
            .get()
            .await
            .map(|pins| pins.iter().filter_map(Pin::what).collect::<Vec<_>>())
    };
    let place = async |path: &str, after: Value| {
        app.put(format!("{path}/place"))
            .acting_as(&ann)
            .json(after)
            .await
            .assert_redirect();
    };
    let [nano_pin, other_pin, group_pin] = [Pinned::Nano(nano.id), Pinned::Nano(other.id), Pinned::Group(group.id)];

    for user in [&ann, &ben] {
        for path in [&first, &second, &shop] {
            app.post(path).acting_as(user).await.assert_redirect();
        }
    }

    place(&shop, json!({})).await;
    assert_eq!(order(&ann).await?, [group_pin, nano_pin, other_pin]);

    place(&first, json!({ "after_nano": other.id })).await;
    assert_eq!(order(&ann).await?, [group_pin, other_pin, nano_pin]);

    place(&first, json!({ "after_group": group.id })).await;
    assert_eq!(order(&ann).await?, [group_pin, nano_pin, other_pin]);

    // What was unpinned meanwhile moves nothing, and doesn't come back...
    app.delete(&shop).acting_as(&ann).await.assert_redirect();
    place(&second, json!({ "after_group": group.id })).await;
    place(&shop, json!({})).await;
    assert_eq!(order(&ann).await?, [nano_pin, other_pin]);

    // A new one goes last, and nobody else's list changed...
    app.post(&shop).acting_as(&ann).await.assert_redirect();
    assert_eq!(order(&ann).await?, [nano_pin, other_pin, group_pin]);
    assert_eq!(order(&ben).await?, [nano_pin, other_pin, group_pin]);

    // An artifact goes between them like the others...
    let page_pin = Pinned::Page(page.id);
    app.post(&trip).acting_as(&ann).await.assert_redirect();
    place(&trip, json!({ "after_nano": nano.id })).await;
    assert_eq!(order(&ann).await?, [nano_pin, page_pin, other_pin, group_pin]);

    place(&shop, json!({ "after_page": page.id })).await;
    assert_eq!(order(&ann).await?, [nano_pin, page_pin, group_pin, other_pin]);

    // And is gone with the artifact...
    pages::delete(page).await?;
    assert_eq!(order(&ann).await?, [nano_pin, group_pin, other_pin]);

    Ok(())
}
