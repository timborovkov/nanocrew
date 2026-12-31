//! What goes wrong in HTML artifacts while people have them open, and who gets to hear of it.

use std::time::Duration;

use app::actions::artifact_problems::{self, MAX_CHARS, MOST, Problem};
use app::actions::nanos::open_conversation;
use app::actions::{chats, members, pages, runs};
use app::ai::NanoAgent;
use app::models::{ArtifactProblem, Nano, Page, PageKind, Person, Run, SpaceMember, Trigger, User};
use app::services::feed::{Feed, FeedEvent};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{join, owner};
use laravel::ai::{Agent, Reply};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
#[path = "support/heard.rs"]
mod heard;

const FINE: &str = "<!doctype html>\n<p>Tea</p>\n<script>draw()</script>";
const BROKEN: &str = "<!doctype html>\n<div>\n<p>Tea</p>\n<script>draw()</script>";
const ERROR: &str = "ReferenceError: draw is not defined";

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
        let home = Self::alone(app).await?;
        join(&home.ben, home.nano.space_id).await?;

        Ok(home)
    }

    /// Without the other person. Once there are two, all that a nano looks at counts as from outside.
    async fn alone(app: Application) -> laravel::Result<Self> {
        app.swap(Sandbox::fake());
        let ann = User::factory().create().await?;
        let ben = User::factory().create().await?;
        let nano = Nano::factory().of(&ann).trusted().create().await?;
        open_conversation(&nano).await?;
        let page = make(&nano, PageKind::Html, FINE).await?;

        Ok(Self {
            app,
            ann,
            ben,
            nano,
            page,
        })
    }

    async fn report(&self, user: &User, revision: u32, problems: Value) -> TestResponse {
        self.app
            .post(format!("/pages/{}/problems", self.page.id))
            .acting_as(user)
            .json(json!({ "revision": revision, "problems": problems }))
            .await
    }

    /// What an open page gets, from its own address and from the one beside the chat.
    async fn seen_by(&self, user: &User) -> Value {
        let at = async |path: String| {
            let html = self.app.get(path).acting_as(user).await.assert_ok().text();

            props(&html)["artifactProblems"].clone()
        };
        let alone = at(format!("/pages/{}", self.page.id)).await;
        let beside = at(format!("/nanos/{}?artifact={}", self.nano.id, self.page.id)).await;
        assert_eq!(alone, beside);

        alone
    }

    async fn kept_for(&self, user: &User) -> laravel::Result<Vec<Problem>> {
        artifact_problems::of(&Page::find_or_fail(self.page.id).await?, Person::from(user)).await
    }

    async fn change(&self, source: &str) -> laravel::Result<Value> {
        let revision = Page::find_or_fail(self.page.id).await?.revision;

        call(
            &self.nano,
            "change_artifact",
            json!({ "id": self.page.id, "revision": revision, "source": source }),
        )
        .await
    }

    async fn look(&self, nano: &Nano) -> laravel::Result<Value> {
        call(nano, "look_at_page", json!({ "id": self.page.id })).await
    }
}

async fn make(nano: &Nano, kind: PageKind, source: &str) -> laravel::Result<Page> {
    pages::make_source(nano, &Sandbox::fake(), kind, None, "Tea", source.to_owned(), false).await
}

/// What came of one call, as whoever it was for sees it.
async fn call(nano: &Nano, tool: &str, arguments: Value) -> laravel::Result<Value> {
    let _fake = NanoAgent::fake().script([Reply::call(tool, arguments), Reply::text("OK.")]);
    run(nano).await?;

    last_answer(nano, owner(nano).await?).await
}

async fn last_answer(nano: &Nano, person: impl Into<Person>) -> laravel::Result<Value> {
    let chat = serde_json::to_value(chats::load(nano, person).await?)?;
    let entries = chat["entries"].as_array().expect("entries");

    Ok(entries
        .iter()
        .rfind(|entry| entry["kind"] == "used")
        .expect("a tool was called")["output"]["value"]
        .clone())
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

async fn was_outside(nano: &Nano) -> laravel::Result<bool> {
    let run = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.desc())
        .first_or_fail()
        .await?;

    Ok(run.outside)
}

/// Everything a page sends to the browser as data.
fn props(html: &str) -> Value {
    let start = html.find("<script data-page").expect("a page");
    let json = &html[start..];
    let json = &json[json.find('>').expect("its end") + 1..json.find("</script>").expect("an end")];

    serde_json::from_str::<Value>(json).expect("JSON")["props"].clone()
}

fn error(says: &str) -> Value {
    json!([{ "kind": "script", "says": says }])
}

#[laravel::test]
async fn what_goes_wrong_is_kept_once_and_shown_to_whoever_it_happened_to(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    assert_eq!(home.seen_by(&home.ann).await["found"], json!([]));

    for _ in 0..2 {
        home.report(
            &home.ann,
            1,
            json!([
                { "kind": "script", "says": ERROR },
                { "kind": "missing", "says": "Picture: /tea.png" },
                { "kind": "script", "says": ERROR },
            ]),
        )
        .await
        .assert_redirect();
    }

    assert_eq!(
        home.seen_by(&home.ann).await,
        json!({
            "page": home.page.id,
            "revision": 1,
            "found": [
                { "kind": "script", "says": ERROR },
                { "kind": "missing", "says": "Picture: /tea.png" },
            ],
        })
    );
    // It can have what Ann typed...
    assert_eq!(home.seen_by(&home.ben).await["found"], json!([]));

    Ok(())
}

#[laravel::test]
async fn only_people_of_the_space_can_report(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let stranger = User::factory().create().await?;
    home.report(&stranger, 1, error(ERROR)).await.assert_not_found();
    home.app
        .post(format!("/pages/{}/problems", home.page.id))
        .json(json!({ "revision": 1, "problems": error(ERROR) }))
        .await
        .assert_unauthorized();
    assert_eq!(ArtifactProblem::query().count().await?, 0);

    home.report(&home.ben, 1, error(ERROR)).await.assert_redirect();
    assert_eq!(home.kept_for(&home.ben).await?.len(), 1);
    assert!(home.kept_for(&home.ann).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn nothing_comes_from_a_public_link(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    home.report(&home.ann, 1, error("a secret error"))
        .await
        .assert_redirect();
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
        assert!(html.contains("draw()"), "the artifact itself is there");
        assert!(!html.contains("a secret error"));
        assert!(props(&html).get("artifactProblems").is_none());
    }

    home.app
        .post(format!("/p/{key}/problems"))
        .json(json!({ "revision": 1, "problems": error(ERROR) }))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn there_is_a_limit_for_each_person_and_each_problem(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let many = |from: usize| -> Value {
        (from..from + MOST)
            .map(|at| json!({ "kind": "console", "says": format!("Error {at}") }))
            .collect()
    };
    home.report(&home.ann, 1, many(0)).await.assert_redirect();
    home.report(&home.ann, 1, many(MOST)).await.assert_redirect();
    let kept = home.kept_for(&home.ann).await?;
    assert_eq!(kept.len(), MOST);
    assert_eq!(kept[MOST - 1].says, format!("Error {}", MOST - 1));

    // Whatever Ann's do, there's room for Ben's...
    let long = format!("a\u{200b}\u{202e}b\n\nc {}", "🍵".repeat(400));
    home.report(&home.ben, 1, json!([{ "kind": "promise", "says": long }]))
        .await
        .assert_redirect();
    let kept = &home.kept_for(&home.ben).await?[0];
    assert_eq!(kept.says.chars().count(), MAX_CHARS);
    assert!(kept.says.starts_with("ab c 🍵"), "{}", kept.says);

    for wrong in [
        json!([]),
        json!([{ "kind": "script", "says": " " }]),
        json!([{ "kind": "script", "says": "a".repeat(1001) }]),
        json!([{ "kind": "other", "says": "a" }]),
        (0..=MOST).map(|_| json!({ "kind": "script", "says": "a" })).collect(),
    ] {
        home.report(&home.ben, 1, wrong).await.assert_unprocessable();
    }
    assert_eq!(home.kept_for(&home.ben).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn only_the_newest_version_has_any(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    home.report(&home.ann, 1, error(ERROR)).await.assert_redirect();
    home.report(&home.ben, 1, error(ERROR)).await.assert_redirect();
    home.report(&home.ann, 2, error(ERROR)).await.assert_redirect();
    assert_eq!(ArtifactProblem::query().count().await?, 2);

    home.change("<p>Tea</p>").await?;
    assert_eq!(ArtifactProblem::query().count().await?, 0);

    // A tab that still has the old one open...
    home.report(&home.ann, 1, error(ERROR)).await.assert_redirect();
    assert_eq!(ArtifactProblem::query().count().await?, 0);

    // The one that comes back is a new version too, and says so by itself if it's still broken...
    home.report(&home.ann, 2, error("Another")).await.assert_redirect();
    pages::restore(&Page::find_or_fail(home.page.id).await?, 1).await?;
    assert_eq!(ArtifactProblem::query().count().await?, 0);

    // Nothing runs in the others...
    let document = make(&home.nano, PageKind::Document, "Tea").await?;
    home.app
        .post(format!("/pages/{}/problems", document.id))
        .acting_as(&home.ann)
        .json(json!({ "revision": 1, "problems": error(ERROR) }))
        .await
        .assert_redirect();
    assert_eq!(ArtifactProblem::query().count().await?, 0);

    home.report(&home.ann, 3, error(ERROR)).await.assert_redirect();
    pages::delete(Page::find_or_fail(home.page.id).await?).await?;
    assert_eq!(ArtifactProblem::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn someone_can_clear_only_their_own(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let stranger = User::factory().create().await?;
    home.report(&home.ann, 1, error(ERROR)).await.assert_redirect();
    home.report(&home.ben, 1, error(ERROR)).await.assert_redirect();
    let clear = async |user: &User| {
        home.app
            .delete(format!("/pages/{}/problems", home.page.id))
            .acting_as(user)
            .await
    };

    clear(&stranger).await.assert_not_found();
    clear(&home.ben).await.assert_redirect();
    assert!(home.kept_for(&home.ben).await?.is_empty());
    assert_eq!(home.kept_for(&home.ann).await?.len(), 1);

    // It may go wrong again...
    home.report(&home.ben, 1, error(ERROR)).await.assert_redirect();
    assert_eq!(home.kept_for(&home.ben).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn whoever_leaves_a_space_leaves_none_behind(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    home.report(&home.ann, 1, error(ERROR)).await.assert_redirect();
    home.report(&home.ben, 1, error(ERROR)).await.assert_redirect();
    let member = SpaceMember::query()
        .filter(SpaceMember::user_id.eq(home.ben.id) & SpaceMember::space_id.eq(home.nano.space_id))
        .first_or_fail()
        .await?;
    assert!(members::remove(&member, &home.ann).await?);

    assert!(home.kept_for(&home.ben).await?.is_empty());
    assert_eq!(home.kept_for(&home.ann).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn only_their_own_open_pages_hear_of_it(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let feed = laravel::resolve::<Feed>().await?;
    let mut anns = feed.follow(&home.ann).await?;
    let mut bens = feed.follow(&home.ben).await?;
    let is_it = |event: &FeedEvent| matches!(event, FeedEvent::ArtifactDataChanged { .. });

    // The same again changes nothing...
    for _ in 0..2 {
        home.report(&home.ann, 1, error(ERROR)).await.assert_redirect();
    }

    let heard = heard::so_far(&home.ann, &mut anns).await?;
    assert_eq!(heard.iter().filter(|event| is_it(event)).count(), 1);
    assert!(!heard::so_far(&home.ben, &mut bens).await?.iter().any(is_it));

    Ok(())
}

#[laravel::test]
async fn a_nano_gets_both_kinds_as_one_list(app: Application) -> laravel::Result<()> {
    let home = Home::alone(app).await?;
    assert!(home.look(&home.nano).await?.get("problems").is_none());

    // It hears of clear mistakes at once, and those bring nothing from outside...
    let changed = home.change(BROKEN).await?;
    assert_eq!(changed["revision"], 2);
    let mistake = json!([{ "found_by": "check", "line": 2, "says": changed["problems"][0]["says"] }]);
    assert_eq!(changed["problems"], mistake);
    assert_eq!(home.look(&home.nano).await?["problems"], mistake);
    assert!(!was_outside(&home.nano).await?);

    home.report(&home.ann, 2, error(ERROR)).await.assert_redirect();
    let looked = home.look(&home.nano).await?;
    assert_eq!(
        looked["problems"],
        json!([
            mistake[0],
            { "found_by": "browser", "kind": "script", "says": ERROR },
        ])
    );
    assert!(was_outside(&home.nano).await?, "it can be a stranger's words");

    // Ben sees the same chat, but not what went wrong for Ann, and her nano hears nothing of his...
    join(&home.ben, home.nano.space_id).await?;
    home.report(&home.ben, 2, error("Ben’s secret")).await.assert_redirect();
    let bens = last_answer(&home.nano, &home.ben).await?;
    assert_eq!(bens["problems"], mistake);
    assert!(!home.look(&home.nano).await?.to_string().contains("Ben’s secret"));

    assert!(home.change(FINE).await?.get("problems").is_none());

    Ok(())
}

#[laravel::test]
async fn a_nano_that_cannot_change_it_hears_nothing_of_the_browser(app: Application) -> laravel::Result<()> {
    let home = Home::alone(app).await?;
    let other = Nano::factory().of(&home.ann).trusted().create().await?;
    open_conversation(&other).await?;
    home.report(&home.ann, 1, error(ERROR)).await.assert_redirect();

    let looked = home.look(&other).await?;
    assert_eq!(looked["title"], "Tea");
    assert!(looked.get("problems").is_none(), "{looked}");
    assert!(!was_outside(&other).await?);

    Ok(())
}

#[laravel::test]
async fn a_new_artifact_with_mistakes_is_saved_and_says_which(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let make = |kind: &str| json!({ "title": "Tea", "kind": kind, "source": BROKEN });
    let made = call(&home.nano, "make_artifact", make("html")).await?;
    assert_eq!(made["revision"], 1);
    assert_eq!(made["problems"][0]["line"], 2);

    // Code only shows, however broken it is...
    let code = call(&home.nano, "make_artifact", make("code")).await?;
    assert!(code.get("problems").is_none());

    Ok(())
}
