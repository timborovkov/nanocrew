//! What other nanos of a space may do with something that one of them made.

use app::actions::nanos::open_conversation;
use app::actions::sources::Rewrite;
use app::actions::{chats, pages, runs};
use app::ai::NanoAgent;
use app::models::{ArtifactComment, Nano, NanoRole, Page, PageKind, PageNano, Trigger, User};
use app::services::sandbox::Sandbox;
use app::testing::{join, owner, settle};
use laravel::ai::{Agent, Reply};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

struct Home {
    app: Application,
    ann: User,
    ben: User,
    maker: Nano,
    other: Nano,
    page: Page,
}

impl Home {
    async fn new(app: Application) -> laravel::Result<Self> {
        app.swap(Sandbox::fake());
        let ann = User::factory().create().await?;
        let ben = User::factory().create().await?;
        let maker = Nano::factory().of(&ann).trusted().create().await?;
        let other = Nano::factory().of(&ann).trusted().create().await?;

        for nano in [&maker, &other] {
            open_conversation(nano).await?;
        }

        join(&ben, maker.space_id).await?;
        let source = "<!doctype html><p>Tea</p>".to_owned();
        let page = pages::make_source(&maker, &Sandbox::fake(), PageKind::Html, None, "Tea", source, false).await?;

        Ok(Self {
            app,
            ann,
            ben,
            maker,
            other,
            page,
        })
    }

    async fn give(&self, by: &User, nano: &Nano, role: &str) -> TestResponse {
        self.app
            .put(format!("/pages/{}/nanos/{}", self.page.id, nano.id))
            .acting_as(by)
            .json(json!({ "role": role }))
            .await
    }

    /// What comes of one call by the other nano.
    async fn call(&self, tool: &str, arguments: Value) -> laravel::Result<Value> {
        let _fake = NanoAgent::fake().script([Reply::call(tool, arguments), Reply::text("OK.")]);
        let person = owner(&self.other).await?;
        runs::enqueue(&self.other, person, Trigger::Message, "Go").await?;
        settle(&self.other).await?;
        let chat = serde_json::to_value(chats::load(&self.other, person).await?)?;
        let entries = chat["entries"].as_array().expect("entries");

        Ok(entries
            .iter()
            .rfind(|entry| entry["tool"] == tool)
            .expect("a tool was called")
            .clone())
    }

    async fn change(&self, seen: u32) -> laravel::Result<Value> {
        let change = json!({ "id": self.page.id, "revision": seen, "source": "<!doctype html><p>Oats</p>" });

        self.call("change_artifact", change).await
    }

    async fn save(&self) -> laravel::Result<Value> {
        let change = json!({ "key": "votes", "value": "1", "version": 0 });

        self.call("save_artifact_data", json!({ "id": self.page.id, "changes": [change] }))
            .await
    }

    async fn revision(&self) -> laravel::Result<u32> {
        Ok(Page::find_or_fail(self.page.id).await?.revision)
    }
}

#[laravel::test]
async fn another_nano_only_looks_until_people_let_it_do_more(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    assert_eq!(home.change(1).await?["failed"], true);
    assert_eq!(home.save().await?["failed"], true);
    let listed = home.call("list_pages", json!({})).await?.to_string();
    assert!(listed.contains("\"you_may\":\"look\""), "{listed}");

    home.give(&home.ann, &home.other, "participant").await.assert_redirect();
    assert_eq!(home.change(1).await?["failed"], true);
    assert_eq!(home.save().await?["failed"], false);
    assert_eq!(home.revision().await?, 1);

    home.app
        .post(format!("/pages/{}/comments", home.page.id))
        .acting_as(&home.ben)
        .json(json!({ "text": "More oats", "revision": 1 }))
        .await
        .assert_redirect();
    let asked = ArtifactComment::query().first_or_fail().await?.id;
    let answer = json!({ "artifact": home.page.id, "comment": asked, "text": "Done." });
    assert_eq!(home.call("answer_comment", answer).await?["failed"], false);

    home.give(&home.ann, &home.other, "editor").await.assert_redirect();
    assert_eq!(home.change(1).await?["failed"], false);
    assert_eq!(home.revision().await?, 2);

    // And it ends as soon as they say so...
    home.give(&home.ann, &home.other, "viewer").await.assert_redirect();
    assert_eq!(home.change(2).await?["failed"], true);
    assert_eq!(home.revision().await?, 2);
    assert_eq!(PageNano::query().count().await?, 0);

    // Also if it was about to save something...
    let page = Page::find_or_fail(home.page.id).await?;
    let change = Rewrite::Whole("<!doctype html><p>Milk</p>".to_owned().into());
    assert!(
        pages::change_source(&home.other, None, &page, 2, None, change, false)
            .await
            .is_err()
    );
    assert_eq!(home.revision().await?, 2);

    Ok(())
}

#[laravel::test]
async fn only_who_decides_about_it_says_what_a_nano_may_do(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    home.give(&home.ben, &home.other, "editor").await.assert_forbidden();
    // The one that made it always may...
    home.give(&home.ann, &home.maker, "viewer").await.assert_not_found();

    let eve = User::factory().create().await?;
    let foreign = Nano::factory().of(&eve).create().await?;
    home.give(&home.ann, &foreign, "editor").await.assert_not_found();
    home.give(&eve, &foreign, "editor").await.assert_not_found();
    assert_eq!(PageNano::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn what_it_changed_shows_in_its_own_chat(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    home.give(&home.ann, &home.other, "editor").await.assert_redirect();
    assert_eq!(home.change(1).await?["failed"], false);

    let person = owner(&home.other).await?;
    let carded = chats::load(&home.other, person).await?.pages();
    let listed = serde_json::to_value(pages::list(&home.other, person, &carded).await?)?;
    assert_eq!(listed[0]["id"], home.page.id);
    assert_eq!(listed[0]["is_others"], true);

    // It's still the maker's, and another space's nano never gets to it...
    assert_eq!(
        serde_json::to_value(pages::list(&home.maker, person, &carded).await?)?[0]["is_others"],
        false
    );
    let eve = User::factory().create().await?;
    let foreign = Nano::factory().of(&eve).create().await?;
    assert!(pages::list(&foreign, &eve, &carded).await?.is_empty());

    let role = PageNano::query().first_or_fail().await?.role;
    assert_eq!(role, NanoRole::Editor);

    Ok(())
}
