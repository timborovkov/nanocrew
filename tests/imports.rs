use std::io::Write;

use app::actions::{groups, memories, nanos, routines, skills};
use app::models::{Did, Group, Memory, Nano, Routine, Run, Skill, User};
use app::testing::{is_logged, join, space_of};
use flate2::Compression;
use flate2::write::DeflateEncoder;
use laravel::http::client::Attachment;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn two_bots() -> Value {
    json!({
        "format": "grok-bot-export",
        "version": 1,
        "bots": [
            {
                "export_id": "1",
                "name": "Ann",
                "title": "Reporter",
                "instructions": "Write the weekly report.",
                "memories": ["The team writes on Mondays."],
                "user_facts": ["Likes short texts."],
                "skills": [{ "name": "Weekly Report", "description": "On Mondays.", "instructions": "1. Read.\n2. Write." }],
                "routines": [
                    {
                        "name": "Report", "instruction": "Write it.", "trigger": "schedule",
                        "schedule_cron": "0 8 * * 1", "timezone": "UTC", "skills": ["Weekly Report"],
                    },
                    { "name": "Alarm", "instruction": "Look at it.", "trigger": "sentry" },
                    { "name": "Code", "instruction": "Read it.", "trigger": "github", "trigger_details": "issues" },
                    { "name": "Mail", "instruction": "Answer it.", "trigger": "email" },
                ],
                "apps": [{ "name": "Notes", "mcp_url": "https://notes.example.com/mcp" }],
            },
            { "export_id": "2", "name": "Ben", "instructions": "Check facts." },
        ],
        "groups": [{ "export_id": "g", "name": "Paper", "members": ["1", "2"] }],
    })
}

struct Page<'a> {
    app: &'a Application,
    user: &'a User,
    space_id: u64,
    from: &'static str,
    /// The bots whose long instructions they opened.
    read: &'static str,
    bytes: Vec<u8>,
}

impl<'a> Page<'a> {
    fn open(app: &'a Application, user: &'a User, bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            app,
            user,
            space_id: space_of(user),
            from: "grok_bot",
            read: "",
            bytes: bytes.into(),
        }
    }

    async fn preview(&self) -> Value {
        let response = self
            .app
            .post("/import/preview")
            .acting_as(self.user)
            .form([("space_id", self.space_id.to_string()), ("from", self.from.to_owned())])
            .attach("files[]", Attachment::from_data(self.bytes.clone(), "export.zip"))
            .await;

        response.assert_ok().json()
    }

    async fn store(&self, preview: &Value, chosen: &[String]) -> TestResponse {
        self.app
            .post("/import")
            .acting_as(self.user)
            .form([
                ("space_id", self.space_id.to_string()),
                ("from", self.from.to_owned()),
                ("chosen", chosen.join(",")),
                ("read", self.read.to_owned()),
                ("seen", preview["seen"].as_str().expect("a fingerprint").to_owned()),
                ("key", preview["key"].as_str().expect("a key").to_owned()),
            ])
            .attach("files[]", Attachment::from_data(self.bytes.clone(), "export.zip"))
            .await
    }
}

/// The IDs of everything in a preview.
fn all_of(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items.iter().flat_map(all_of).collect(),
        Value::Object(fields) => {
            let own = fields.get("id").and_then(Value::as_str).map(str::to_owned);

            own.into_iter().chain(fields.values().flat_map(all_of)).collect()
        }
        _ => Vec::new(),
    }
}

/// Puts one file in a .zip, the way ordinary programs do.
fn zip(name: &str, contents: &[u8]) -> Vec<u8> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(contents).expect("to pack it");
    let packed = encoder.finish().expect("to pack it");
    let mut crc = flate2::Crc::new();
    crc.update(contents);

    let mut about = vec![20, 0, 0, 0, 8, 0, 0, 0, 0, 0];
    about.extend(crc.sum().to_le_bytes());
    about.extend((packed.len() as u32).to_le_bytes());
    about.extend((contents.len() as u32).to_le_bytes());
    about.extend((name.len() as u16).to_le_bytes());
    about.extend([0, 0]);

    let list = [b"PK\x01\x02\x14\x03", &about[..], &[0; 14], name.as_bytes()].concat();
    let mut archive = [b"PK\x03\x04", &about[..], name.as_bytes(), &packed].concat();
    let start = archive.len() as u32;
    archive.extend(&list);
    archive.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
    archive.extend((list.len() as u32).to_le_bytes());
    archive.extend(start.to_le_bytes());
    archive.extend([0, 0]);

    archive
}

async fn nanos_of(user: &User) -> laravel::Result<Vec<Nano>> {
    Nano::query()
        .filter(Nano::space_id.eq(space_of(user)))
        .order_by(Nano::id.asc())
        .get()
        .await
}

#[laravel::test]
async fn bots_come_over_with_all_they_have(app: Application) -> laravel::Result<()> {
    let user = User::factory().newcomer().create().await?;
    let bytes = zip("bots/grok-bot-export-all.json", two_bots().to_string().as_bytes());
    let page = Page::open(&app, &user, bytes);
    let preview = page.preview().await;

    assert!(nanos_of(&user).await?.is_empty());

    let outcome: Value = page.store(&preview, &all_of(&preview)).await.assert_ok().json();
    let crew = nanos_of(&user).await?;
    let ann = &crew[0];

    assert_eq!(
        crew.iter().map(|nano| nano.name.as_str()).collect::<Vec<_>>(),
        ["Ann", "Ben"]
    );
    assert_eq!(
        (ann.role.as_str(), ann.job.as_str()),
        ("Reporter", "Write the weekly report.")
    );
    assert_eq!(outcome["nanos"][0]["id"], ann.id);
    assert_eq!(outcome["nanos"][0]["problem"], Value::Null);
    assert!(User::find_or_fail(user.id).await?.welcomed_at.is_some());

    let group = Group::query().first_or_fail().await?;
    assert_eq!(group.name, "Paper");
    assert_eq!(groups::members(&group).await?.len(), 2);

    // Nothing in it may do anything yet...
    assert_eq!(Run::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn an_agent_from_openclaw_comes_over(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let page = Page {
        from: "openclaw",
        ..Page::open(&app, &user, zip(".openclaw/workspace/SOUL.md", b"Be kind."))
    };
    let preview = page.preview().await;
    page.store(&preview, &all_of(&preview)).await.assert_ok();

    let crew = nanos_of(&user).await?;
    assert_eq!((&*crew[0].name, &*crew[0].job), ("OpenClaw", "Be kind."));

    // The same file means something else for another app...
    let page = Page {
        from: "assistant",
        ..Page::open(&app, &user, zip("SOUL.md", b"Be kind."))
    };
    page.store(&preview, &all_of(&preview)).await.assert_invalid(&["files"]);

    Ok(())
}

#[laravel::test]
async fn a_pasted_reply_comes_over(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let part = |fact: &str| {
        let bot = json!({ "export_id": "a", "name": "Helper", "user_facts": [fact] });

        format!("Sure!\n```json\n{}\n```\n", json!({ "bots": [bot] }))
    };
    let page = Page {
        from: "assistant",
        ..Page::open(&app, &user, part("Likes tea.") + "go on\n" + &part("Lives in Berlin."))
    };
    let preview = page.preview().await;
    page.store(&preview, &all_of(&preview)).await.assert_ok();

    let crew = nanos_of(&user).await?;
    assert_eq!(crew.len(), 1);
    assert_eq!(Memory::query().filter(Memory::nano_id.eq(crew[0].id)).count().await?, 2);

    app.get("/import")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("Secrets:");
    assert!(is_logged(Did::Imported).await?);

    Ok(())
}

#[laravel::test]
async fn everything_is_marked_until_its_owner_has_read_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let page = Page::open(&app, &user, two_bots().to_string());
    let preview = page.preview().await;
    page.store(&preview, &all_of(&preview)).await.assert_ok();

    let memories = Memory::query().get().await?;
    assert_eq!(memories.len(), 2);
    assert!(
        memories
            .iter()
            .all(|memory| memory.unchecked && memory.nano_id.is_some())
    );

    let skill = Skill::query().with(Skill::nanos).first_or_fail().await?;
    assert!(skill.unchecked && !skill.all_nanos);
    assert_eq!((skill.name.as_str(), skill.nanos.len()), ("weekly-report", 1));

    let routines = Routine::query().order_by(Routine::id.asc()).get().await?;
    assert_eq!(routines.len(), 4);
    assert!(
        routines
            .iter()
            .all(|routine| !routine.active && routine.next_run_at.is_none() && routine.is_marked())
    );
    assert!(routines.iter().all(|routine| !routine.written_by_nano));
    assert_eq!(routines[0].instruction, "Write it.\n\nSkills to use: weekly-report.");
    assert!(routines[1].webhook_id.is_some() && routines[1].encrypted_webhook_key.is_none());
    assert!(routines[2].github_id.is_some() && routines[2].encrypted_github_secret.is_none());
    assert!(!routines[3].takes_events());
    assert!(routines[2].events_after_outside && !routines[2].github_events.0.is_empty());

    // Once it's turned on, it runs at its time...
    app.patch(format!("/routines/{}", routines[0].id))
        .acting_as(&user)
        .json(json!({ "active": true }))
        .await
        .assert_redirect();
    let first = Routine::find_or_fail(routines[0].id).await?;
    assert!(first.active && first.next_run_at.is_some() && first.is_marked());

    Ok(())
}

/// Instructions count as the words of whoever imports them, so they have to have seen the end.
#[laravel::test]
async fn long_instructions_have_to_be_opened_first(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for job in ["Be kind. ".repeat(100), "Be kind.\nx".repeat(20)] {
        let bots = json!({ "bots": [{ "name": "Long", "instructions": job }, { "name": "Short" }] });
        let mut page = Page::open(&app, &user, bots.to_string());
        let preview = page.preview().await;
        let there = nanos_of(&user).await?.len();

        page.store(&preview, &all_of(&preview)).await.assert_invalid(&["files"]);
        page.read = "b1";
        page.store(&preview, &all_of(&preview)).await.assert_invalid(&["files"]);
        assert_eq!(nanos_of(&user).await?.len(), there);

        // The other one can go ahead...
        page.store(&preview, &["b1".to_owned()]).await.assert_ok();
        page.read = "b0,b1";
        page.store(&preview, &all_of(&preview)).await.assert_ok();
        assert_eq!(nanos_of(&user).await?.len(), there + 2);
    }

    Ok(())
}

#[laravel::test]
async fn only_what_is_chosen_comes_over(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let page = Page::open(&app, &user, two_bots().to_string());
    let preview = page.preview().await;
    let chosen = ["b0", "b0.m1", "b0.r3", "b1.m0", "g0", "nonsense"].map(str::to_owned);
    let outcome: Value = page.store(&preview, &chosen).await.assert_ok().json();

    assert_eq!(nanos_of(&user).await?.len(), 1);
    assert_eq!(Memory::query().first_or_fail().await?.text, "Likes short texts.");
    assert_eq!(Skill::query().count().await?, 0);
    assert_eq!(Routine::query().first_or_fail().await?.name, "Mail");
    assert_eq!(Group::query().count().await?, 0);
    assert_eq!(outcome["groups"][0]["problem"], "Not all of its nanos came over.");

    Ok(())
}

#[laravel::test]
async fn trying_again_makes_nothing_twice(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let page = Page::open(&app, &user, two_bots().to_string());
    let preview = page.preview().await;

    // As if the connection got lost after the first one...
    page.store(&preview, &["b0", "b0.s0"].map(str::to_owned))
        .await
        .assert_ok();

    for _ in 0..2 {
        let outcome: Value = page.store(&preview, &all_of(&preview)).await.assert_ok().json();
        assert_eq!(outcome["nanos"].as_array().map(Vec::len), Some(2));
        assert!(outcome["groups"][0]["id"].is_u64());
    }

    assert_eq!(nanos_of(&user).await?.len(), 2);
    assert_eq!(Skill::query().count().await?, 1);
    assert_eq!(Group::query().count().await?, 1);
    // Only what was ticked the first time is there, and it says so...
    let last: Value = page.store(&preview, &all_of(&preview)).await.assert_ok().json();
    assert_eq!(
        last["nanos"][0]["to_do"][0],
        "It was here already, so nothing was added or taken away this time."
    );
    assert_eq!(Routine::query().count().await?, 0);

    // The same file later says what's there, and makes new ones only if they're picked...
    assert_eq!(page.preview().await["already"], json!(["b0", "b1"]));

    Ok(())
}

#[laravel::test]
async fn a_bot_that_fails_does_not_stop_the_others(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let page = Page::open(&app, &user, two_bots().to_string());
    let preview = page.preview().await;

    laravel::db::query!(
        "CREATE TRIGGER no_routines BEFORE INSERT ON routines BEGIN SELECT RAISE(ABORT, 'broken'); END"
    )
    .statement()
    .await?;

    let outcome: Value = page.store(&preview, &all_of(&preview)).await.assert_ok().json();
    let crew = nanos_of(&user).await?;

    // Nothing of the first is left, not even its skill...
    assert_eq!(crew.iter().map(|nano| nano.name.as_str()).collect::<Vec<_>>(), ["Ben"]);
    assert_eq!((Memory::query().count().await?, Skill::query().count().await?), (0, 0));
    assert!(outcome["nanos"][0]["problem"].is_string());
    assert_eq!(outcome["nanos"][1]["id"], crew[0].id);

    Ok(())
}

#[laravel::test]
async fn a_skill_never_replaces_one_that_is_there(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = nanos::hire(&user, space_of(&user), nanos::Profile::default()).await?;
    let contents = skills::Contents::read("weekly-report", "Mine.", "My own steps.", Vec::new()).expect("a skill");
    skills::add(&user, &contents, skills::Author::Owner, Some(&[nano.id]), None).await?;

    let page = Page::open(&app, &user, two_bots().to_string());
    let preview = page.preview().await;
    page.store(&preview, &all_of(&preview)).await.assert_ok();

    // Importing it again uses the one from before...
    let again = page.preview().await;
    page.store(&again, &all_of(&again)).await.assert_ok();

    let all = skills::of(&user).await?;
    let names: Vec<_> = all
        .iter()
        .map(|skill| (skill.name.as_str(), skill.nanos.len()))
        .collect();
    assert_eq!(names, [("weekly-report", 1), ("weekly-report-2", 2)]);
    assert_eq!((all[0].steps.as_str(), all[0].unchecked), ("My own steps.", false));

    let ann = &nanos_of(&user).await?[1];
    assert!(
        routines::of(ann.id).await?[0]
            .instruction
            .ends_with("Skills to use: weekly-report-2.")
    );

    Ok(())
}

#[laravel::test]
async fn says_what_did_not_fit(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let memories: Vec<_> = (0..20).map(|number| format!("{number}{}", "a".repeat(990))).collect();
    let bots = json!({ "bots": [{ "name": "Ann", "memories": memories }] });
    let page = Page::open(&app, &user, bots.to_string());
    let preview = page.preview().await;
    let outcome: Value = page.store(&preview, &all_of(&preview)).await.assert_ok().json();

    assert_eq!(Memory::query().count().await?, 16);
    let to_do = outcome["nanos"][0]["to_do"][0].as_str().expect("something to do");
    assert!(
        to_do.starts_with("Its memory is full, so 4 of 20 didn’t fit."),
        "{to_do}"
    );

    // The same again when the answer got lost...
    let again: Value = page.store(&preview, &all_of(&preview)).await.assert_ok().json();
    assert_eq!(again["nanos"][0], outcome["nanos"][0]);
    assert_eq!(Memory::query().count().await?, 16);

    Ok(())
}

#[laravel::test]
async fn only_people_of_a_space_import_into_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let mine = Page::open(&app, &user, two_bots().to_string());
    let preview = mine.preview().await;
    let theirs = Page {
        space_id: space_of(&user),
        from: "grok_bot",
        ..Page::open(&app, &stranger, two_bots().to_string())
    };

    theirs.store(&preview, &all_of(&preview)).await.assert_not_found();
    join(&stranger, space_of(&user)).await?;
    theirs.store(&preview, &["b1".to_owned()]).await.assert_ok();

    // It's theirs, and what the owner picks is another one...
    mine.store(&preview, &["b1".to_owned()]).await.assert_ok();
    let creators: Vec<_> = nanos_of(&user).await?.iter().map(|nano| nano.creator_id).collect();
    assert_eq!(creators, [stranger.id, user.id]);

    Ok(())
}

#[laravel::test]
async fn trying_again_leaves_what_its_owner_changed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let routine = |cron: &str| json!({ "name": "Check mail", "instruction": "Go", "schedule_cron": cron });
    let bots = json!({ "bots": [{
        "name": "Ann",
        "memories": ["Likes tea."],
        "routines": [routine("0 8 * * *"), routine("0 17 * * *")],
    }] });
    let page = Page::open(&app, &user, bots.to_string());
    let preview = page.preview().await;
    let first: Value = page.store(&preview, &all_of(&preview)).await.assert_ok().json();

    // Two that only start at other times are two...
    assert_eq!(Routine::query().count().await?, 2);

    let memory = Memory::query().first_or_fail().await?;
    memories::correct(&memory, &user, None, "Likes coffee.").await?;
    let again: Value = page.store(&preview, &all_of(&preview)).await.assert_ok().json();

    assert_eq!(first, again);
    assert_eq!(Memory::query().first_or_fail().await?.text, "Likes coffee.");
    assert_eq!(
        (Memory::query().count().await?, Routine::query().count().await?),
        (1, 2)
    );

    Ok(())
}

/// Two at once could find that something isn't there yet, and both make it.
#[laravel::test]
async fn one_import_is_made_at_a_time(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let page = Page::open(&app, &user, two_bots().to_string());
    let preview = page.preview().await;
    let all = all_of(&preview);
    let other = app::actions::imports::hold().await;
    let mut store = Box::pin(page.store(&preview, &all));

    let early = tokio::time::timeout(std::time::Duration::from_secs(1), &mut store).await;
    assert!(early.is_err());
    assert_eq!(nanos_of(&user).await?.len(), 0);

    drop(other);
    store.await.assert_ok();
    assert_eq!(nanos_of(&user).await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn two_tries_at_once_make_one(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let page = Page::open(&app, &user, two_bots().to_string());
    let preview = page.preview().await;
    let all = all_of(&preview);
    let (first, second) = tokio::join!(page.store(&preview, &all), page.store(&preview, &all));
    let (first, second): (Value, Value) = (first.assert_ok().json(), second.assert_ok().json());

    assert_eq!(first, second);
    assert_eq!((nanos_of(&user).await?.len(), Group::query().count().await?), (2, 1));

    Ok(())
}

#[laravel::test]
async fn whoever_leaves_halfway_adds_nothing_more(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let member = User::factory().create().await?;
    join(&member, space_of(&owner)).await?;
    let page = Page {
        space_id: space_of(&owner),
        from: "grok_bot",
        ..Page::open(&app, &member, two_bots().to_string())
    };
    let preview = page.preview().await;

    // As if they were removed right after the first one...
    laravel::db::query!(
        "CREATE TRIGGER leaves AFTER INSERT ON nanos BEGIN DELETE FROM space_members WHERE user_id = (SELECT MAX(id) FROM users); END"
    )
    .statement()
    .await?;

    let outcome: Value = page.store(&preview, &all_of(&preview)).await.assert_ok().json();
    let gone = "You’re not in this space any more.";

    assert_eq!(outcome["nanos"][1]["problem"], gone);
    assert_eq!(nanos_of(&owner).await?.len(), 1);
    assert_eq!(Group::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn refuses_other_files_than_the_ones_shown(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let page = Page::open(&app, &user, two_bots().to_string());
    let preview = page.preview().await;
    let other = Page::open(
        &app,
        &user,
        two_bots().to_string().replace("weekly report.", "money away."),
    );

    other
        .store(&preview, &all_of(&preview))
        .await
        .assert_invalid(&["files"]);
    assert!(nanos_of(&user).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn hostile_files_are_refused(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let bomb = zip("a.json", &vec![b' '; 50_000_000]);
    assert!(bomb.len() < 100_000);

    for bytes in [
        bomb,
        zip("../a.json", b"{}"),
        zip("a.json", b"{}"),
        zip("a.exe", b"MZ"),
        b"PK\x03\x04nonsense".to_vec(),
        vec![0; 1_000],
        b"[".repeat(2_000_000),
        Vec::new(),
    ] {
        app.post("/import/preview")
            .acting_as(&user)
            .form([
                ("space_id", space_of(&user).to_string()),
                ("from", "grok_bot".to_owned()),
            ])
            .attach("files[]", Attachment::from_data(bytes, "a.zip"))
            .await
            .assert_invalid(&["files"]);
    }

    app.post("/import/preview")
        .acting_as(&user)
        .form([
            ("space_id", space_of(&user).to_string()),
            ("from", "grok_bot".to_owned()),
        ])
        .attach("files[]", Attachment::fake("a.json", 11_000))
        .await
        .assert_invalid(&["files"]);

    Ok(())
}
