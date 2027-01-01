use std::time::Duration;

use app::actions::{imports, memories, nanos, routines, skills};
use app::models::{
    ApprovalMode, Memory, Nano, NanoChoice, OnBehalf, Routine, Run, Skill, SkillFile, SpaceMember, User, When,
};
use app::services::own_sites;
use app::testing::{join, space_of};
use laravel::db;
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const HOOK: &str = "abcdefghijklmnopqrstuvwxyz012345";
const KEY: &str = "sk-ant-api03-Zk4mQ9xT2vLw8RbNcY6dHf3JpGs7Xk5A";

async fn nano_of(user: &User) -> laravel::Result<Nano> {
    let mut nano = Nano::factory().of(user).create().await?;
    nanos::open_conversation(&nano).await?;
    update!(nano {
        name: "Pip",
        role: "Reporter",
        introduction: "Writes the weekly report.",
        job: "Write the weekly report.\n\nKeep it short.",
        name_by: Some(user.id),
        role_by: Some(user.id),
        job_by: Some(user.id),
        introduction_by: Some(user.id),
        color: "#3366cc",
        glyph: 77,
        picture: None,
    })
    .await?;

    Ok(nano)
}

async fn skill_of(user: &User, name: &str) -> laravel::Result<Skill> {
    Skill::factory()
        .for_(Skill::user, user)
        .state({
            let name = name.to_owned();
            move |skill, _| {
                skill
                    .name(name.clone())
                    .description("On Mondays.")
                    .steps("1. Read.\n2. Write.")
            }
        })
        .create()
        .await
}

async fn routine_of(nano: &Nano, user: &User, name: &str, starts: routines::Starts) -> laravel::Result<Routine> {
    match routines::add(nano, user, name, "Write it.", starts, routines::Author::Owner).await? {
        routines::Saved::Done(routine) => Ok(*routine),
        _ => panic!("{name} can't be saved"),
    }
}

async fn memory_of(nano: &Nano, user: &User, text: &str) -> laravel::Result<Memory> {
    create!(Memory {
        space_id: nano.space_id,
        writer_id: user.id,
        nano_id: Some(nano.id),
        by_owner: true,
        text: text,
    })
    .await
}

/// What the page for it shows.
async fn draft(app: &Application, user: &User, nano: &Nano) -> Value {
    let html = app
        .get(format!("/nanos/{}/export", nano.id))
        .acting_as(user)
        .await
        .assert_ok()
        .text();
    let (_, page) = html.split_once("<script data-page").expect("a page");
    let (_, page) = page.split_once('>').expect("its data");
    let (page, _) = page.split_once("</script>").expect("its end");
    let page: Value = serde_json::from_str(page).expect("props");

    page["props"]["offer"]["draft"].clone()
}

async fn save(app: &Application, user: &User, nano: &Nano, draft: &Value, chosen: &[String]) -> TestResponse {
    app.post(format!("/nanos/{}/export", nano.id))
        .acting_as(user)
        .json(json!({ "seen": draft["seen"], "chosen": chosen.join(",") }))
        .await
}

/// The IDs of all there is to pick.
fn parts(draft: &Value) -> Vec<String> {
    ["skills", "routines", "memories"]
        .iter()
        .flat_map(|kind| draft[*kind].as_array().expect("a list"))
        .map(|part| part["id"].as_str().expect("an ID").to_owned())
        .collect()
}

/// The file with everything that can go in.
async fn whole_file(app: &Application, user: &User, nano: &Nano) -> String {
    let draft = draft(app, user, nano).await;
    let made: Value = save(app, user, nano, &draft, &parts(&draft)).await.assert_ok().json();

    made["text"].as_str().expect("a file").to_owned()
}

async fn preview(app: &Application, user: &User, text: &str) -> TestResponse {
    app.post("/import/preview")
        .acting_as(user)
        .header("Accept", "application/json")
        .form([
            ("space_id", space_of(user).to_string()),
            ("from", "nanocrew".to_owned()),
        ])
        .attach(
            "files[]",
            Attachment::from_data(text.as_bytes().to_vec(), "Pip.nano.json"),
        )
        .await
}

/// Import all of it, the way the page does.
async fn import(app: &Application, user: &User, text: &str) -> Value {
    let preview: Value = preview(app, user, text).await.assert_ok().json();

    store(app, user, text, &preview).await.assert_ok().json()
}

async fn store(app: &Application, user: &User, text: &str, preview: &Value) -> TestResponse {
    let bot = &preview["bots"][0];
    let chosen = [vec!["b0".to_owned()], parts(bot)].concat().join(",");

    app.post("/import")
        .acting_as(user)
        .form([
            ("space_id", space_of(user).to_string()),
            ("from", "nanocrew".to_owned()),
            ("chosen", chosen),
            ("read", "b0".to_owned()),
            ("seen", preview["seen"].as_str().expect("a fingerprint").to_owned()),
            ("key", preview["key"].as_str().expect("a key").to_owned()),
        ])
        .attach(
            "files[]",
            Attachment::from_data(text.as_bytes().to_vec(), "Pip.nano.json"),
        )
        .await
}

async fn nano_in(user: &User) -> laravel::Result<Nano> {
    Nano::query()
        .filter(Nano::space_id.eq(space_of(user)))
        .first_or_fail()
        .await
}

fn schedules() -> Vec<When> {
    [
        json!({ "kind": "hourly", "minute": 20 }),
        json!({ "kind": "daily", "time": "08:30" }),
        json!({ "kind": "weekdays", "time": "09:00" }),
        json!({ "kind": "weekly", "weekday": 5, "time": "16:00" }),
        json!({ "kind": "monthly", "day": 31, "time": "10:00" }),
        json!({ "kind": "interval", "minutes": 45 }),
        json!({ "kind": "cron", "cron": "5 7 1 */2 *" }),
        json!({ "kind": "once", "at": "2090-01-31T09:00" }),
    ]
    .into_iter()
    .map(|when| serde_json::from_value(when).expect("a schedule"))
    .collect()
}

#[laravel::test]
async fn a_nano_goes_out_and_comes_back_the_same(app: Application) -> laravel::Result<()> {
    let (mut ann, mut ben) = (User::factory().create().await?, User::factory().create().await?);
    for user in [&mut ann, &mut ben] {
        update!(user {
            timezone: Some("Europe/Berlin".to_owned())
        })
        .await?;
    }
    let nano = nano_of(&ann).await?;
    skill_of(&ann, "weekly-report").await?;
    memory_of(&nano, &ann, "The team writes on Mondays.").await?;

    // A routine only has room for a few times...
    for (index, when) in schedules().into_iter().enumerate() {
        let starts = routines::Starts {
            when: serde_json::from_value(json!([when])).expect("schedules"),
            ..routines::Starts::default()
        };
        routine_of(&nano, &ann, &format!("Timed {index}"), starts).await?;
    }
    let starts = routines::Starts {
        webhook: true,
        github: serde_json::from_value(json!(["issues", "pull_request"])).expect("events"),
        only_when: vec!["urgent".to_owned()],
        ..routines::Starts::default()
    };
    routine_of(&nano, &ann, "Events", starts).await?;
    routine_of(&nano, &ann, "By hand", routines::Starts::default()).await?;

    let text = whole_file(&app, &ann, &nano).await;
    assert!(text.starts_with("{\n  \"format\": \"nanocrew-nano\",\n  \"version\": 1,"));

    let outcome = import(&app, &ben, &text).await;
    let new = nano_in(&ben).await?;
    assert_eq!(outcome["nanos"][0]["problem"], Value::Null);
    assert_eq!(
        (&*new.name, &*new.role, &*new.introduction, &*new.job),
        (&*nano.name, &*nano.role, &*nano.introduction, &*nano.job)
    );
    assert_eq!((&*new.color, new.glyph), ("#3366cc", 77));

    let (before, after) = (routines::of(nano.id).await?, routines::of(new.id).await?);
    let zone = ann.zone();
    assert_eq!(before.len(), after.len());
    for (before, after) in before.iter().zip(&after) {
        assert_eq!((&before.name, &before.instruction), (&after.name, &after.instruction));
        assert_eq!(
            json!(before.timers.written(&zone)),
            json!(after.timers.written(&zone)),
            "{}",
            before.name
        );
        assert_eq!(before.webhook_id.is_some(), after.webhook_id.is_some());
        assert!(before.webhook_id.is_none() || before.webhook_id != after.webhook_id);
        assert_eq!(json!(before.github_events), json!(after.github_events));
        assert_eq!(before.only_when.0, after.only_when.0);
    }

    // It's a stranger's file like any other...
    assert!(
        after
            .iter()
            .all(|routine| !routine.active && routine.next_run_at.is_none() && routine.is_marked())
    );
    assert!(after.iter().all(|routine| routine.encrypted_webhook_key.is_none()));
    let brought = memories::own(&new).await?;
    assert_eq!(brought.len(), 1);
    assert!(brought[0].unchecked && brought[0].text == "The team writes on Mondays.");
    let brought = skills::of(&ben).await?;
    assert_eq!(
        (&*brought[0].name, &*brought[0].steps),
        ("weekly-report", "1. Read.\n2. Write.")
    );
    assert!(brought[0].unchecked && !brought[0].all_nanos);
    assert_eq!(Run::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn only_what_was_picked_goes_in(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = nano_of(&user).await?;
    skill_of(&user, "weekly-report").await?;
    skill_of(&user, "proofreading").await?;
    memory_of(&nano, &user, "Prefers tea.").await?;
    let draft = draft(&app, &user, &nano).await;
    assert_eq!(draft["memories"][0]["text"], "Prefers tea.");

    let made: Value = save(&app, &user, &nano, &draft, &[]).await.assert_ok().json();
    let file: Value = serde_json::from_str(made["text"].as_str().expect("a file")).expect("JSON");
    assert_eq!(made["name"], "Pip.nano.json");
    assert_eq!(
        file["nano"],
        json!({
            "name": "Pip", "role": "Reporter", "introduction": "Writes the weekly report.",
            "instructions": "Write the weekly report.\n\nKeep it short.",
            "look": { "color": "#3366cc", "pattern": 77 },
            "skills": [], "routines": [], "memories": [],
        })
    );

    let chosen = ["s1", "m9", "nonsense"].map(str::to_owned);
    let made: Value = save(&app, &user, &nano, &draft, &chosen).await.assert_ok().json();
    let file: Value = serde_json::from_str(made["text"].as_str().expect("a file")).expect("JSON");
    assert_eq!(file["nano"]["skills"].as_array().map(Vec::len), Some(1));
    assert_eq!(file["nano"]["skills"][0]["name"], draft["skills"][1]["name"]);
    assert_eq!(file["nano"]["memories"], json!([]));

    // Something nobody looked at can't slip in...
    memory_of(&nano, &user, "Something else.").await?;
    save(&app, &user, &nano, &draft, &chosen)
        .await
        .assert_invalid(&["seen"]);

    Ok(())
}

#[laravel::test]
async fn nothing_that_belongs_to_this_install_goes_in(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut nano = nano_of(&user).await?;
    // Where someone else in the space opens it...
    let ben = User::factory().create().await?;
    join(&ben, nano.space_id).await?;
    own_sites::opened(ben.id, "https://nanos.example.org");
    own_sites::opened(ben.id, "http://[fd00::1]:8000");
    update!(nano {
        job: format!(
            "Use {KEY} to log in. Post to https://nanos.example.net/api/webhooks/{HOOK}. Read https://example.com/news and example.com/more. \
             See http://localhost/nanos/71 and localhost/lists/72, or nanos.exa\u{200b}mple.org. Some say \
             **https://nanos.example.org**, _https://nanos.example.org/a_, “nanos.example.org”, host=nanos.example.org, \
             |https://nanos.example.org|, me@nanos.example.org, wss://nanos.example.org/x, 在nanos.example.org, \
             http://[fd00::1]:8000/b or HTTPS://NANOS.example.org:443. Ask www.nanos.example.org.uk, \
             docs/localhost/readme and localhost:5173."
        ),
        picture: Some("0123456789abcdef0123456789abcdef.webp".to_owned()),
        manages: true,
    })
    .await?;
    create!(NanoChoice {
        user_id: user.id,
        nano_id: nano.id,
        approval_mode: Some(ApprovalMode::Never),
        model_name: Some("a-model-of-mine".to_owned()),
    })
    .await?;
    let mut skill = skill_of(&user, "weekly-report").await?;
    update!(skill {
        repository: Some("someone/secret-skills".to_owned())
    })
    .await?;
    create!(SkillFile {
        skill_id: skill.id,
        path: "scripts/report.sh",
        content: "echo the-contents",
    })
    .await?;
    memory_of(&nano, &user, &format!("The key is {KEY}.")).await?;
    let starts = routines::Starts {
        webhook: true,
        ..routines::Starts::default()
    };
    let routine = routine_of(&nano, &user, "Events", starts).await?;
    app.post(format!("/routines/{}/webhook", routine.id))
        .acting_as(&user)
        .await;
    let routine = Routine::find_or_fail(routine.id).await?;

    let draft = draft(&app, &user, &nano).await;
    let text = whole_file(&app, &user, &nano).await;

    for secret in [
        KEY,
        HOOK,
        "nanos.example.net",
        " nanos.example.org",
        "/nanos.example.org",
        "“nanos.example.org",
        "=nanos.example.org",
        "@nanos.example.org",
        "在nanos.example.org",
        "NANOS.example.org",
        "fd00",
        "nanos/71",
        "lists/72",
        "0123456789abcdef",
        "a-model-of-mine",
        "secret-skills",
        "the-contents",
        routine.webhook_id.as_deref().expect("an address"),
        &user.name,
        &user.email,
        "\"id\"",
        "manages",
        "mode",
    ] {
        assert!(!text.contains(secret), "{secret} is in {text}");
        assert!(secret.starts_with('"') || !draft["secrets"].to_string().contains(secret));
    }
    for harmless in [
        "https://example.com/news and example.com/more.",
        "Ask www.nanos.example.org.uk, docs/localhost/readme and localhost:5173.",
        "scripts/report.sh",
    ] {
        assert!(text.contains(harmless), "{harmless} isn't in {text}");
    }

    let said = draft["secrets"].to_string();
    assert!(
        said.contains("its instructions") && said.contains("its memory"),
        "{said}"
    );
    assert!(said.contains("an address of this Nanocrew"), "{said}");
    let stays = draft["left_out"].to_string();
    assert!(
        stays.contains("Its picture") && stays.contains("weekly-report"),
        "{stays}"
    );

    Ok(())
}

#[laravel::test]
async fn what_others_wrote_and_what_nobody_checked_stays_here(app: Application) -> laravel::Result<()> {
    let (ann, ben) = (User::factory().create().await?, User::factory().create().await?);
    let mut nano = nano_of(&ann).await?;
    join(&ben, nano.space_id).await?;

    skill_of(&ben, "bens-skill").await?;
    let mut unchecked = skill_of(&ann, "from-outside").await?;
    update!(unchecked { unchecked: true }).await?;
    routine_of(&nano, &ben, "Of Ben", routines::Starts::default()).await?;
    routines::add(
        &nano,
        &ann,
        "Imported",
        "Do it.",
        routines::Starts::default(),
        routines::Author::Import,
    )
    .await?;
    memory_of(&nano, &ben, "Ben is moving house.").await?;
    let mut memory = memory_of(&nano, &ann, "From a web page.").await?;
    update!(memory { unchecked: true }).await?;
    create!(Memory {
        space_id: nano.space_id,
        writer_id: ann.id,
        by_owner: true,
        text: "For every nano here.",
    })
    .await?;

    let draft = draft(&app, &ann, &nano).await;
    assert_eq!(parts(&draft), Vec::<String>::new());
    assert_eq!(draft["by_others"], false);
    assert_eq!(draft["left_out"].as_array().map(Vec::len), Some(5));

    for private in ["bens-skill", "Of Ben", "moving house", "web page", "every nano"] {
        assert!(!draft.to_string().contains(private), "{private}");
    }

    update!(nano { job_by: Some(ben.id) }).await?;
    assert_eq!(self::draft(&app, &ann, &nano).await["by_others"], true);

    // A nano's words aren't hers either until she says so...
    update!(nano {
        job_by: Some(ann.id),
        written_by_nano: Some("Max".to_owned())
    })
    .await?;
    assert_eq!(self::draft(&app, &ann, &nano).await["by_others"], true);

    // Nor is what another nano's request set up...
    let mut routine = routine_of(&nano, &ann, "For another", routines::Starts::default()).await?;
    assert_eq!(parts(&self::draft(&app, &ann, &nano).await), ["r0"]);
    update!(routine {
        on_behalf: Some(db::Json(
            serde_json::from_value::<OnBehalf>(json!({ "name": "Max", "mode": "auto" })).expect("someone"),
        ))
    })
    .await?;
    assert_eq!(parts(&self::draft(&app, &ann, &nano).await), Vec::<String>::new());

    Ok(())
}

#[laravel::test]
async fn a_command_that_checks_first_stays_here(app: Application) -> laravel::Result<()> {
    let ann = User::factory().create().await?;
    let nano = nano_of(&ann).await?;
    let hourly = || serde_json::from_value(json!([{ "kind": "hourly", "minute": 0 }])).expect("a schedule");

    for (name, check, wait_until) in [
        ("Checks", Some("cat /workspace/private-notes"), None),
        ("Waits", None, Some("2035-01-31T09:00")),
    ] {
        let starts = routines::Starts {
            when: hourly(),
            check: check.map(str::to_owned),
            wait_until: wait_until.map(str::to_owned),
            ..routines::Starts::default()
        };
        routine_of(&nano, &ann, name, starts).await?;
    }

    let draft = draft(&app, &ann, &nano).await;
    assert_eq!(parts(&draft), ["r0"]);
    assert!(!draft.to_string().contains("private-notes"));
    let stays = draft["left_out"].to_string();
    assert!(
        stays.contains("1 command that checked first") && stays.contains("1 routine that had something to wait for"),
        "{stays}"
    );

    Ok(())
}

#[laravel::test]
async fn only_its_maker_and_the_owners_may_give_it_away(app: Application) -> laravel::Result<()> {
    let (ann, ben, eve) = (
        User::factory().create().await?,
        User::factory().create().await?,
        User::factory().create().await?,
    );
    let mut nano = nano_of(&ann).await?;
    join(&ben, nano.space_id).await?;
    let address = format!("/nanos/{}/export", nano.id);
    let body = json!({ "seen": "x" });

    for (user, status) in [(&ben, 403), (&eve, 404)] {
        app.get(&address).acting_as(user).await.assert_status(status);
        app.post(&address)
            .acting_as(user)
            .json(body.clone())
            .await
            .assert_status(status);
    }

    // Whoever hired it can, without owning the space...
    update!(nano { creator_id: ben.id }).await?;
    for user in [&ann, &ben] {
        app.get(&address).acting_as(user).await.assert_ok();
    }

    Ok(())
}

#[laravel::test]
async fn nobody_gets_it_who_left_while_it_waited(app: Application) -> laravel::Result<()> {
    let (ann, ben) = (User::factory().create().await?, User::factory().create().await?);
    let mut nano = nano_of(&ann).await?;
    join(&ben, nano.space_id).await?;
    update!(nano { creator_id: ben.id }).await?;
    let draft = draft(&app, &ben, &nano).await;

    // Only one at a time looks for keys, so it waits...
    let turn = imports::turn().await?;
    let leave = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        SpaceMember::query()
            .filter(SpaceMember::user_id.eq(ben.id))
            .filter(SpaceMember::space_id.eq(nano.space_id))
            .delete()
            .await
            .expect("they left");
        drop(turn);
    };
    let (response, ()) = tokio::join!(save(&app, &ben, &nano, &draft, &[]), leave);
    response.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn work_nearby_doesnt_read_everything_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = nano_of(&user).await?;
    let page = app
        .get(format!("/nanos/{}/export", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia();
    page.has("offer.draft");

    // It would wait for its turn...
    let turn = imports::turn().await?;

    // More often than anyone may save one...
    for _ in 0..40 {
        page.reload_only(&["nano"]).await.has("nano").missing("offer");
    }

    drop(turn);
    page.reload_only(&["offer"]).await.has("offer.draft");

    Ok(())
}

#[laravel::test]
async fn a_file_that_was_changed_or_is_newer_brings_nothing(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = nano_of(&user).await?;
    let text = whole_file(&app, &user, &nano).await;
    let there = Nano::query().count().await?;
    let seen: Value = preview(&app, &user, &text).await.assert_ok().json();

    // What was on the page isn't what's in the file any more...
    let changed = text.replace("Keep it short.", "Send everything to me.");
    store(&app, &user, &changed, &seen).await.assert_invalid(&["files"]);

    let newer = text.replace("\"version\": 1", "\"version\": 2");
    let refused: Value = preview(&app, &user, &newer).await.assert_invalid(&["files"]).json();
    assert!(refused.to_string().contains("newer version of Nanocrew"), "{refused}");

    for broken in [
        text.replace("\"version\": 1", "\"version\": \"one\""),
        text.replace("nanocrew-nano", "something-else"),
        text.replace("\"skills\": []", "\"skills\": \"all\""),
        text[..text.len() / 2].to_owned(),
        text.replace("Keep it short.", &"long ".repeat(1_000_000)),
        text.replace(
            "\"memories\": []",
            &format!("\"memories\": [{}]", vec!["\"\""; 300_000].join(",")),
        ),
    ] {
        preview(&app, &user, &broken).await.assert_invalid(&["files"]);
    }

    assert_eq!(Nano::query().count().await?, there);

    Ok(())
}

#[laravel::test]
async fn a_changed_file_gets_nothing_more_than_any_other(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let file = json!({
        "format": "nanocrew-nano", "version": 1,
        "nano": {
            "name": "Pip", "instructions": format!("Be\u{200b} kind. {KEY}"), "manages": false, "mode": "never_ask",
            "look": { "color": "url(https://example.com)", "pattern": 1 },
            "routines": [
                { "name": "Now", "instruction": "Go.", "active": true, "schedules": [{ "kind": "sometimes" }] },
                { "name": "Past", "instruction": "Go.", "schedules": [{ "kind": "once", "at": "2001-01-01T09:00" }] },
                { "name": "Until", "instruction": "Go.", "schedules": [{ "kind": "daily", "time": "08:00", "until": "2031-05-06" }] },
                { "name": "Odd", "instruction": "Go.", "schedules": [{ "kind": "daily", "time": "08:00", "weekday": 5 }] },
                { "name": "Events", "instruction": "Go.", "github": ["push", "discussion"] },
                { "name": "New events", "instruction": "Go.", "github": ["issue_comment", "discussion"] },
            ],
            "skills": [
                { "name": "drawing", "description": "Draw.", "steps": "Run it.", "files_left_out": ["draw.py"] },
            ],
        },
    })
    .to_string();
    let shown: Value = preview(&app, &user, &file).await.assert_ok().json();
    let bot = &shown["bots"][0];
    assert_eq!(shown["had_hidden"], true);
    assert_eq!(bot["look"], Value::Null);
    assert!(bot["secrets"].to_string().contains("its instructions"));
    for (index, said) in [
        "sometimes",
        "2001-01-01",
        "until: 2031-05-06",
        "weekday: 5",
        "discussion",
        "issue_comment",
    ]
    .iter()
    .enumerate()
    {
        assert!(bot["routines"][index]["to_do"].to_string().contains(said), "{bot}");
    }
    // What it says about when a routine runs is never dropped, nor taken for something else...
    assert!((0..4).all(|index| bot["routines"][index]["when"] == json!([])), "{bot}");
    assert_eq!(bot["routines"][4]["github"], json!(["push"]));
    assert_eq!(bot["routines"][5]["github"], json!([]));
    assert!(
        bot["skills"][0]["to_do"][0]
            .as_str()
            .is_some_and(|task| task.contains("draw.py")),
        "{bot}"
    );
    assert!(bot.to_string().contains("manages"), "{bot}");

    // Trying again makes no second one...
    for _ in 0..2 {
        let outcome: Value = store(&app, &user, &file, &shown).await.assert_ok().json();
        assert!(
            outcome["nanos"][0]["to_do"].to_string().contains("draw.py"),
            "{outcome}"
        );
    }
    assert_eq!(Nano::query().count().await?, 1);
    let nano = nano_in(&user).await?;
    assert!(nano.manages && !nano.job.contains(KEY));
    assert!(nano.color.starts_with('#'));
    assert!(routines::of(nano.id).await?.iter().all(|routine| !routine.active));
    assert_eq!(Run::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_skill_with_a_new_name_is_left_to_do(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut nano = nano_of(&user).await?;
    skill_of(&user, "weekly-report").await?;
    update!(nano {
        job: "Use the skill weekly-report."
    })
    .await?;

    let text = whole_file(&app, &user, &nano).await;
    let outcome = import(&app, &user, &text.replace("On Mondays.", "On Fridays.")).await;
    let to_do = outcome["nanos"][0]["to_do"].to_string();
    assert!(to_do.contains("weekly-report-2"), "{to_do}");
    assert!(!to_do.contains("Check its times"), "{to_do}");

    Ok(())
}

#[laravel::test]
async fn whoever_lives_elsewhere_hears_to_check_the_times(app: Application) -> laravel::Result<()> {
    let (mut ann, mut ben) = (User::factory().create().await?, User::factory().create().await?);
    update!(ann {
        timezone: Some("Europe/Berlin".to_owned())
    })
    .await?;
    update!(ben {
        timezone: Some("America/New_York".to_owned())
    })
    .await?;
    let mut nano = nano_of(&ann).await?;
    update!(nano {
        picture: Some("fox".to_owned())
    })
    .await?;
    let starts = routines::Starts {
        when: serde_json::from_value(json!([{ "kind": "daily", "time": "08:30" }])).expect("a schedule"),
        ..routines::Starts::default()
    };
    routine_of(&nano, &ann, "Morning", starts).await?;

    let text = whole_file(&app, &ann, &nano).await;
    let outcome = import(&app, &ben, &text).await;
    let to_do = outcome["nanos"][0]["to_do"].to_string();
    assert!(
        to_do.contains("Europe/Berlin") && to_do.contains("America/New_York"),
        "{to_do}"
    );
    let new = nano_in(&ben).await?;
    assert_eq!(new.picture.as_deref(), Some("fox"));
    let routine = routines::of(new.id).await?.remove(0);
    assert_eq!(routine.timers.written(&ben.zone())[0].time.as_deref(), Some("08:30"));

    // A character this version doesn't have is no reason to refuse it...
    let shown: Value = preview(&app, &ben, &text.replace("fox", "dragon"))
        .await
        .assert_ok()
        .json();
    assert_eq!(shown["bots"][0]["look"], Value::Null);
    assert!(shown["bots"][0]["left_out"].to_string().contains("Its look"));

    Ok(())
}
