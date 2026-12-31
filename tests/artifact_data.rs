//! What HTML artifacts remember, for everyone in a space and for each person alone.

use std::collections::BTreeMap;
use std::time::Duration;

use app::actions::artifact_data::{self, Change, Part, Refused};
use app::actions::nanos::open_conversation;
use app::actions::sources::Rewrite;
use app::actions::{chats, members, pages, runs};
use app::ai::NanoAgent;
use app::models::{
    ApprovalMode, ArtifactEntry, Nano, Page, PageKind, Person, Run, RunStatus, SpaceMember, Trigger, User,
};
use app::services::feed::{Feed, FeedEvent, Following};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{join, owner};
use laravel::ai::{Agent, Reply};
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
#[path = "support/heard.rs"]
mod heard;

const APP: &str = "<!doctype html><p id=\"votes\"></p><script>nanocrew.shared.get('votes')</script>";

/// An artifact, whoever hired its nano, and someone else in the same space.
struct Home {
    app: Application,
    ann: User,
    ben: User,
    nano: Nano,
    page: Page,
}

impl Home {
    async fn new(app: Application) -> laravel::Result<Self> {
        let ann = User::factory().create().await?;
        let ben = User::factory().create().await?;
        let nano = Nano::factory().of(&ann).trusted().create().await?;
        open_conversation(&nano).await?;
        join(&ben, nano.space_id).await?;
        let page = make(&nano, PageKind::Html).await?;

        Ok(Self {
            app,
            ann,
            ben,
            nano,
            page,
        })
    }

    async fn put(&self, user: &User, scope: &str, changes: Value) -> TestResponse {
        self.app
            .put(format!("/pages/{}/data", self.page.id))
            .acting_as(user)
            .json(json!({ "scope": scope, "changes": changes }))
            .await
    }

    /// What an open page gets, from its own address and from the one beside the chat.
    async fn seen_by(&self, user: &User) -> Value {
        let alone = self.data_at(user, &format!("/pages/{}", self.page.id)).await;
        let beside = self
            .data_at(user, &format!("/nanos/{}?artifact={}", self.nano.id, self.page.id))
            .await;

        for part in ["page", "shared", "mine"] {
            assert_eq!(alone[part], beside[part]);
        }

        alone
    }

    async fn data_at(&self, user: &User, path: &str) -> Value {
        let html = self.app.get(path).acting_as(user).await.assert_ok().text();

        props(&html)["artifactData"].clone()
    }

    /// What an entry that everyone shares says, and its version.
    async fn shared(&self, key: &str) -> laravel::Result<Option<(String, u64)>> {
        let mut entries = artifact_data::entries(&self.page, Part::Shared).await?;

        Ok(entries.remove(key).map(|saved| (saved.value, saved.version)))
    }

    async fn call(&self, nano: &Nano, tool: &str, arguments: Value) -> laravel::Result<Value> {
        let _fake = NanoAgent::fake().script([Reply::call(tool, arguments), Reply::text("OK.")]);
        run(nano).await?;
        let chat = serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?;
        let entries = chat["entries"].as_array().expect("entries");

        Ok(entries
            .iter()
            .rfind(|entry| entry["kind"] == "used")
            .expect("a tool was called")["output"]
            .clone())
    }
}

async fn make(nano: &Nano, kind: PageKind) -> laravel::Result<Page> {
    pages::make_source(nano, &Sandbox::fake(), kind, None, "Votes", APP.to_owned(), false).await
}

async fn run(nano: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;
    runs::enqueue(nano, owner(nano).await?, Trigger::Message, "Go").await?;

    for _ in 0..6000 {
        if !runner.is_active(nano.id) {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano never finished");
}

async fn last_run() -> laravel::Result<Run> {
    Run::query().order_by(Run::id.desc()).first_or_fail().await
}

/// Everything a page sends to the browser as data.
fn props(html: &str) -> Value {
    let start = html.find("<script data-page").expect("a page");
    let json = &html[start..];
    let json = &json[json.find('>').expect("its end") + 1..json.find("</script>").expect("an end")];

    serde_json::from_str::<Value>(json).expect("JSON")["props"].clone()
}

fn change(key: &str, value: &str, seen: impl Into<Option<u64>>) -> Change {
    Change {
        key: key.to_owned(),
        value: Some(value.to_owned()),
        seen: seen.into(),
    }
}

async fn data_events(person: &User, events: &mut Following) -> laravel::Result<usize> {
    let events = heard::so_far(person, events).await?;

    Ok(events
        .iter()
        .filter(|event| matches!(event, FeedEvent::ArtifactDataChanged { .. }))
        .count())
}

#[laravel::test]
async fn two_people_who_change_the_same_entry_do_not_overwrite_each_other(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;

    home.put(
        &home.ann,
        "shared",
        json!([{ "key": "votes", "value": "1", "version": 0 }]),
    )
    .await
    .assert_redirect();
    let (_, seen) = home.shared("votes").await?.expect("an entry");

    // Both saw the same one, and only the first gets to change it. What goes with the second isn't saved either...
    home.put(
        &home.ben,
        "shared",
        json!([{ "key": "votes", "value": "2", "version": seen }]),
    )
    .await
    .assert_redirect();
    home.put(
        &home.ann,
        "shared",
        json!([{ "key": "other", "value": "1", "version": 0 }, { "key": "votes", "value": "9", "version": seen }]),
    )
    .await
    .assert_invalid(&["version"]);
    let (value, newer) = home.shared("votes").await?.expect("an entry");
    assert_eq!(value, "2");
    assert!(newer > seen);
    assert!(home.shared("other").await?.is_none());

    // The same goes for one who thinks there's nothing yet, who deletes, and who doesn't say what they saw...
    for change in [
        json!({ "key": "votes", "value": "9", "version": 0 }),
        json!({ "key": "votes", "value": null, "version": seen }),
    ] {
        home.put(&home.ann, "shared", json!([change]))
            .await
            .assert_invalid(&["version"]);
    }
    home.put(&home.ann, "shared", json!([{ "key": "votes", "value": "9" }]))
        .await
        .assert_invalid(&["changes"]);

    // Different entries don't get in each other's way...
    home.put(
        &home.ann,
        "shared",
        json!([{ "key": " ann ", "value": "{\"at\":1.50}", "version": 0 }]),
    )
    .await
    .assert_redirect();
    home.put(
        &home.ben,
        "shared",
        json!([{ "key": "votes", "value": null, "version": newer }]),
    )
    .await
    .assert_redirect();
    assert!(home.shared("votes").await?.is_none());

    // It comes back just as it was sent...
    let shown = home.seen_by(&home.ben).await;
    assert_eq!(shown["page"], home.page.id);
    assert_eq!(shown["shared"][" ann "]["value"], "{\"at\":1.50}");

    Ok(())
}

#[laravel::test]
async fn what_is_one_persons_own_reaches_nobody_else(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let home = Home::new(app).await?;

    // The last one counts there, because it's only ever them...
    for value in ["\"dark\"", "\"bens own\""] {
        home.put(&home.ben, "mine", json!([{ "key": "theme", "value": value }]))
            .await
            .assert_redirect();
    }
    home.put(&home.ann, "mine", json!([{ "key": "theme", "value": "\"ann\"" }]))
        .await
        .assert_redirect();

    assert_eq!(home.seen_by(&home.ben).await["mine"]["theme"]["value"], "\"bens own\"");
    let anns = home.seen_by(&home.ann).await;
    assert_eq!(anns["mine"]["theme"]["value"], "\"ann\"");
    assert_eq!(anns["shared"], json!({}));

    // Not even the nano's owner, nor the nano...
    let whole = home
        .app
        .get(format!("/pages/{}", home.page.id))
        .acting_as(&home.ann)
        .await
        .text();
    assert!(!whole.contains("bens own"));
    let read = home
        .call(&home.nano, "read_artifact_data", json!({ "id": home.page.id }))
        .await?;
    assert_eq!(read["value"]["entries"], json!([]));

    // Each deletes only their own...
    home.app
        .delete(format!("/pages/{}/data/mine", home.page.id))
        .acting_as(&home.ben)
        .await
        .assert_redirect();
    assert_eq!(home.seen_by(&home.ben).await["mine"], json!({}));
    assert_eq!(home.seen_by(&home.ann).await["mine"]["theme"]["value"], "\"ann\"");

    Ok(())
}

#[laravel::test]
async fn someone_from_another_space_gets_nowhere(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let stranger = User::factory().create().await?;
    let changes = json!([{ "key": "votes", "value": "1", "version": 0 }]);

    for scope in ["shared", "mine"] {
        home.put(&stranger, scope, changes.clone()).await.assert_not_found();
    }

    for path in ["data", "data/mine"] {
        home.app
            .delete(format!("/pages/{}/{path}", home.page.id))
            .acting_as(&stranger)
            .await
            .assert_not_found();
    }

    assert_eq!(ArtifactEntry::query().count().await?, 0);

    // Someone in the space who may not manage it can use it, but not empty it for everyone...
    home.put(&home.ben, "shared", changes).await.assert_redirect();
    home.app
        .delete(format!("/pages/{}/data", home.page.id))
        .acting_as(&home.ben)
        .await
        .assert_forbidden();
    assert!(home.shared("votes").await?.is_some());
    home.app
        .delete(format!("/pages/{}/data", home.page.id))
        .acting_as(&home.ann)
        .await
        .assert_redirect();
    assert!(home.shared("votes").await?.is_none());

    // Nothing but HTML remembers anything...
    let letter = make(&home.nano, PageKind::Document).await?;
    home.app
        .put(format!("/pages/{}/data", letter.id))
        .acting_as(&home.ann)
        .json(json!({ "scope": "mine", "changes": [{ "key": "a", "value": "1" }] }))
        .await
        .assert_invalid(&["changes"]);
    assert_eq!(
        home.data_at(&home.ann, &format!("/pages/{}", letter.id)).await,
        Value::Null
    );

    Ok(())
}

#[laravel::test]
async fn there_is_an_end_to_how_much_it_remembers(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let (ann, ben) = (Part::Own(Person::from(&home.ann)), Part::Own(Person::from(&home.ben)));
    let text = |bytes: usize| format!("\"{}\"", "a".repeat(bytes - 2));
    let save = async |part, changes| artifact_data::save(&home.page, part, changes).await;
    let is_wrong = |saved: Result<_, Refused>| matches!(saved, Err(Refused::Other(_)));

    let long = "k".repeat(artifact_data::MAX_KEY_CHARS + 1);
    let large = text(artifact_data::MAX_VALUE_BYTES + 1);
    for wrong in [
        change("", "1", 0),
        change(&long, "1", 0),
        change("a", &large, 0),
        change("a", "not JSON", 0),
        change("a", "", 0),
    ] {
        assert!(is_wrong(save(Part::Shared, vec![wrong]).await?));
    }
    assert!(is_wrong(save(Part::Shared, Vec::new()).await?));
    assert!(is_wrong(
        save(Part::Shared, vec![change("a", "1", 0), change("a", "2", 0)]).await?
    ));

    // Half of an emoji is fine, because JavaScript can cut one...
    assert!(save(ann, vec![change("half", r#""\ud83d""#, None)]).await?.is_ok());

    // Each part has room for this much, whatever is in the others...
    let whole = text(artifact_data::MAX_VALUE_BYTES);
    let fits = artifact_data::MAX_BYTES / artifact_data::MAX_VALUE_BYTES - 1;
    let filling = (0..fits).map(|n| change(&n.to_string(), &whole, 0)).collect();
    assert!(save(Part::Shared, filling).await?.is_ok());
    assert_eq!(
        save(Part::Shared, vec![change("more", &whole, 0)]).await?,
        Err(Refused::Full)
    );
    assert!(save(ben, vec![change("more", &whole, None)]).await?.is_ok());

    for start in (0..artifact_data::MAX_ENTRIES).step_by(artifact_data::MAX_CHANGES) {
        let many = (start..start + artifact_data::MAX_CHANGES).map(|n| change(&format!("n{n}"), "1", None));
        let saved = save(ann, many.collect()).await?;
        // Together with the emoji, the last ones are one too many...
        assert_eq!(
            saved.is_ok(),
            start + artifact_data::MAX_CHANGES < artifact_data::MAX_ENTRIES
        );
    }

    // A full one can still change and shrink...
    let (_, version) = home.shared("0").await?.expect("an entry");
    assert!(save(Part::Shared, vec![change("0", "1", version)]).await?.is_ok());

    Ok(())
}

#[laravel::test]
async fn an_artifact_that_never_stops_saving_is_slowed_down(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    // The limit gives a try back every half second...
    home.app.freeze_time();

    for value in 0..120 {
        home.put(&home.ann, "mine", json!([{ "key": "a", "value": value.to_string() }]))
            .await
            .assert_redirect();
    }

    home.put(&home.ann, "mine", json!([{ "key": "a", "value": "120" }]))
        .await
        .assert_status(429);
    // Only for whoever has it open...
    home.put(&home.ben, "mine", json!([{ "key": "a", "value": "1" }]))
        .await
        .assert_redirect();

    Ok(())
}

#[laravel::test]
async fn it_stays_with_a_new_version_and_goes_with_the_artifact(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let own = Part::Own(Person::from(&home.ben));
    artifact_data::save(&home.page, Part::Shared, vec![change("votes", "3", 0)])
        .await?
        .expect("saved");
    artifact_data::save(&home.page, own, vec![change("theme", "\"dark\"", None)])
        .await?
        .expect("saved");
    let before = home.seen_by(&home.ben).await;

    pages::change_source(
        &home.nano,
        &Sandbox::fake(),
        &home.page,
        1,
        None,
        Rewrite::Whole("<p>Another</p>".to_owned().into()),
        false,
    )
    .await?;
    pages::restore(&Page::find_or_fail(home.page.id).await?, 1).await?;
    let after = home.seen_by(&home.ben).await;
    assert_eq!((&after["shared"], &after["mine"]), (&before["shared"], &before["mine"]));
    assert_eq!(after["shared"]["votes"]["value"], "3");

    pages::delete(Page::find_or_fail(home.page.id).await?).await?;
    assert_eq!(ArtifactEntry::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_public_link_shows_nothing_of_it_and_saves_nothing(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    artifact_data::save(&home.page, Part::Shared, vec![change("votes", "\"a secret vote\"", 0)])
        .await?
        .expect("saved");
    home.app
        .put(format!("/pages/{}/link", home.page.id))
        .acting_as(&home.ann)
        .json(json!({ "revision": 1, "follows": true }))
        .await
        .assert_redirect();
    let key = Page::find_or_fail(home.page.id).await?.share_key.expect("a key");

    // Not even for those who could see it in the app...
    let guest = home.app.get(format!("/p/{key}")).await.assert_ok().text();
    let member = home
        .app
        .get(format!("/p/{key}"))
        .acting_as(&home.ann)
        .await
        .assert_ok()
        .text();

    for html in [guest, member] {
        assert!(html.contains("nanocrew.shared"), "the artifact itself is there");
        assert!(!html.contains("a secret vote"));
        assert!(props(&html).get("artifactData").is_none());
    }

    home.app
        .put(format!("/pages/{}/data", home.page.id))
        .json(json!({ "scope": "shared", "changes": [{ "key": "a", "value": "1", "version": 0 }] }))
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn open_pages_hear_of_a_change_if_they_may_see_it(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let stranger = User::factory().create().await?;
    let feed = laravel::resolve::<Feed>().await?;
    let mut anns = feed.follow(&home.ann).await?;
    let mut bens = feed.follow(&home.ben).await?;
    let mut strangers = feed.follow(&stranger).await?;

    let shared = json!([{ "key": "votes", "value": "1", "version": 0 }]);
    home.put(&home.ann, "shared", shared).await.assert_redirect();
    assert_eq!(data_events(&home.ann, &mut anns).await?, 1);
    assert_eq!(data_events(&home.ben, &mut bens).await?, 1);
    assert_eq!(data_events(&stranger, &mut strangers).await?, 0);

    // The same value again is no change...
    for _ in 0..2 {
        home.put(&home.ann, "mine", json!([{ "key": "theme", "value": "1" }]))
            .await
            .assert_redirect();
    }
    assert_eq!(data_events(&home.ann, &mut anns).await?, 1);
    assert_eq!(data_events(&home.ben, &mut bens).await?, 0);

    Ok(())
}

#[laravel::test]
async fn whoever_leaves_a_space_takes_only_their_own_along(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let elsewhere = Nano::factory().of(&home.ben).create().await?;
    let other = make(&elsewhere, PageKind::Html).await?;
    let own = Part::Own(Person::from(&home.ben));

    for (page, part) in [(&home.page, own), (&home.page, Part::Shared), (&other, own)] {
        artifact_data::save(page, part, vec![change("a", "1", 0)])
            .await?
            .expect("saved");
    }

    let member = SpaceMember::query()
        .filter(SpaceMember::user_id.eq(home.ben.id) & SpaceMember::space_id.eq(home.nano.space_id))
        .first_or_fail()
        .await?;
    assert!(members::remove(&member, &home.ann).await?);

    assert!(artifact_data::entries(&home.page, own).await?.is_empty());
    assert_eq!(artifact_data::entries(&home.page, Part::Shared).await?.len(), 1);
    assert_eq!(artifact_data::entries(&other, own).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_nano_of_the_space_reads_the_shared_part(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let home = Home::new(app).await?;
    let long = format!("\"{}\"", "a".repeat(20_000));
    artifact_data::save(
        &home.page,
        Part::Shared,
        vec![
            change("a", "{\"done\":true}", 0),
            change("b1", &long, 0),
            change("b2", &long, 0),
            change("half", r#""\ud83d""#, 0),
        ],
    )
    .await?
    .expect("saved");

    // It gets as much as fits, and reads on from there...
    let first = home
        .call(&home.nano, "read_artifact_data", json!({ "id": home.page.id }))
        .await?["value"]
        .clone();
    assert_eq!(first["entries"][0]["value"], json!({ "done": true }));
    assert_eq!(
        (&first["entries"][1]["key"], &first["has_more"]),
        (&json!("b1"), &json!(true))
    );
    let rest = home
        .call(
            &home.nano,
            "read_artifact_data",
            json!({ "id": home.page.id, "after": "b1" }),
        )
        .await?["value"]
        .clone();
    assert_eq!(
        (&rest["entries"][0]["key"], &rest["has_more"]),
        (&json!("b2"), &json!(false))
    );
    assert_eq!(rest["entries"][1]["value"], r#""\ud83d""#);
    let some = home
        .call(
            &home.nano,
            "read_artifact_data",
            json!({ "id": home.page.id, "starting_with": "h" }),
        )
        .await?;
    assert_eq!(some["value"]["entries"].as_array().map(Vec::len), Some(1));

    // Another nano of the space can too, and one of another space finds nothing...
    let other = Nano::factory().of(&home.ann).trusted().create().await?;
    open_conversation(&other).await?;
    let read = home
        .call(&other, "read_artifact_data", json!({ "id": home.page.id }))
        .await?;
    assert_eq!(read["value"]["entries"][0]["key"], "a");
    let elsewhere = User::factory().create().await?;
    let stranger = Nano::factory().of(&elsewhere).trusted().create().await?;
    open_conversation(&stranger).await?;
    let read = home
        .call(&stranger, "read_artifact_data", json!({ "id": home.page.id }))
        .await?;
    assert!(read.to_string().contains("no HTML artifact"), "{read}");

    Ok(())
}

#[laravel::test]
async fn a_nano_changes_the_shared_part_of_its_own_artifacts(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let home = Home::new(app).await?;
    let save = |changes: Value| json!({ "id": home.page.id, "changes": changes });

    let made = home
        .call(
            &home.nano,
            "save_artifact_data",
            save(json!([{ "key": "votes", "value": "{\"tea\":1}" }])),
        )
        .await?;
    let version = made["value"]["saved"][0]["version"].as_u64().expect("a version");
    assert_eq!(home.shared("votes").await?, Some(("{\"tea\":1}".to_owned(), version)));
    assert_eq!(last_run().await?.changed_records, 0);

    // Ben is quicker, so what the nano saw is old. That changed nothing, so it doesn't count...
    home.put(
        &home.ben,
        "shared",
        json!([{ "key": "votes", "value": "2", "version": version }]),
    )
    .await
    .assert_redirect();
    let late = home
        .call(
            &home.nano,
            "save_artifact_data",
            save(json!([{ "key": "votes", "value": "9", "version": version }])),
        )
        .await?;
    assert!(late.to_string().contains("Read it again"), "{late}");
    assert_eq!(last_run().await?.changed_records, 0);
    let (value, version) = home.shared("votes").await?.expect("an entry");
    assert_eq!(value, "2");

    home.call(
        &home.nano,
        "save_artifact_data",
        save(json!([{ "key": "votes", "version": version }])),
    )
    .await?;
    assert_eq!(home.shared("votes").await?, None);
    assert_eq!(last_run().await?.changed_records, 1);

    // Another nano's artifact isn't its to change...
    let other = Nano::factory().of(&home.ann).trusted().create().await?;
    open_conversation(&other).await?;
    let refused = home
        .call(
            &other,
            "save_artifact_data",
            save(json!([{ "key": "votes", "value": "1" }])),
        )
        .await?;
    assert!(refused.to_string().contains("You made nothing"), "{refused}");
    assert_eq!(home.shared("votes").await?, None);

    Ok(())
}

#[laravel::test]
async fn a_nano_that_read_what_others_entered_asks_before_it_changes_it(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let home = Home::new(app).await?;
    let mut ann = User::find_or_fail(home.ann.id).await?;
    update!(ann {
        approval_mode: ApprovalMode::Ask
    })
    .await?;

    for (reads, status) in [(false, RunStatus::Completed), (true, RunStatus::Waiting)] {
        let nano = Nano::factory().of(&home.ann).create().await?;
        open_conversation(&nano).await?;
        let page = make(&nano, PageKind::Html).await?;
        let save = Reply::call(
            "save_artifact_data",
            json!({ "id": page.id, "changes": [{ "key": "votes", "value": "1" }] }),
        );
        let _fake = NanoAgent::fake().script(if reads {
            vec![Reply::call("read_artifact_data", json!({ "id": page.id })), save]
        } else {
            vec![save, Reply::text("OK.")]
        });

        run(&nano).await?;

        assert_eq!(last_run().await?.status, status);
        let saved = artifact_data::entries(&page, Part::Shared).await?;
        assert_eq!(saved.is_empty(), reads);

        if reads {
            // The card says which artifact it's about...
            let chat = serde_json::to_value(chats::load(&nano, &home.ann).await?)?.to_string();
            assert!(chat.contains("\"artifact\":\"Votes\""), "{chat}");
        }
    }

    Ok(())
}

/// Two people at the same moment, over and over, without a vote getting lost.
#[laravel::test]
async fn nothing_gets_lost_when_many_save_at_once(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let add = async || {
        for _ in 0..10 {
            loop {
                let (votes, seen) = home.shared("votes").await?.unwrap_or(("0".to_owned(), 0));
                let more = (votes.parse::<u64>().expect("a number") + 1).to_string();

                match artifact_data::save(&home.page, Part::Shared, vec![change("votes", &more, seen)]).await? {
                    Ok(_) => break,
                    Err(refused) => assert_eq!(refused, Refused::Stale("votes".to_owned())),
                }
            }
        }

        Ok::<_, laravel::Error>(())
    };

    tokio::try_join!(add(), add(), add())?;
    let entries: BTreeMap<_, _> = artifact_data::entries(&home.page, Part::Shared).await?;
    assert_eq!(entries["votes"].value, "30");

    Ok(())
}
