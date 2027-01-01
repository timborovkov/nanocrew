//! What people say about artifacts, and what their nano does about it.

use std::time::Duration;

use app::actions::artifact_comments::{self, Said};
use app::actions::nanos::open_conversation;
use app::actions::{chats, pages, runs};
use app::ai::NanoAgent;
use app::models::{ArtifactComment, Nano, NewBlock, Page, PageKind, Run, Spot, Trigger, User};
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

/// An artifact, whoever hired its nano, and someone else who may be in the same space.
struct Home {
    app: Application,
    ann: User,
    ben: User,
    nano: Nano,
    page: Page,
}

impl Home {
    async fn with(app: Application, kind: PageKind, source: &str) -> laravel::Result<Self> {
        app.swap(Sandbox::fake());
        let ann = User::factory().create().await?;
        let ben = User::factory().create().await?;
        let nano = Nano::factory().of(&ann).trusted().create().await?;
        open_conversation(&nano).await?;
        let page = pages::make_source(&nano, &Sandbox::fake(), kind, None, "Tea", source.to_owned(), false).await?;

        Ok(Self {
            app,
            ann,
            ben,
            nano,
            page,
        })
    }

    async fn new(app: Application) -> laravel::Result<Self> {
        Self::with(app, PageKind::Document, "# Tea\n\nBuy oats and milk.").await
    }

    async fn say(&self, user: &User, comment: Value) -> TestResponse {
        self.app
            .post(format!("/pages/{}/comments", self.page.id))
            .acting_as(user)
            .json(comment)
            .await
    }

    /// What an open artifact gets, from its own address and from the one beside the chat.
    async fn seen_by(&self, user: &User) -> Vec<Value> {
        let at = async |path: String| {
            let html = self.app.get(path).acting_as(user).await.assert_ok().text();

            props(&html)["artifactComments"].clone()
        };
        let alone = at(format!("/pages/{}", self.page.id)).await;
        let beside = at(format!("/nanos/{}?artifact={}", self.nano.id, self.page.id)).await;
        assert_eq!(alone, beside);
        assert_eq!(alone["page"], self.page.id);

        alone["all"].as_array().expect("comments").clone()
    }

    /// What came of one call, as whoever it was for sees it.
    async fn call(&self, tool: &str, arguments: Value) -> laravel::Result<Value> {
        let _fake = NanoAgent::fake().script([Reply::call(tool, arguments), Reply::text("OK.")]);
        let person = owner(&self.nano).await?;
        runs::enqueue(&self.nano, person, Trigger::Message, "Go").await?;
        finish(&self.nano).await?;
        let chat = serde_json::to_value(chats::load(&self.nano, person).await?)?;
        let entries = chat["entries"].as_array().expect("entries");

        Ok(entries
            .iter()
            .rfind(|entry| entry["kind"] == "used")
            .expect("a tool was called")["output"]
            .clone())
    }

    async fn look(&self) -> laravel::Result<Value> {
        Ok(self.call("look_at_page", json!({ "id": self.page.id })).await?["value"].clone())
    }

    async fn last_run(&self) -> laravel::Result<Run> {
        Run::query()
            .filter(Run::nano_id.eq(self.nano.id))
            .order_by(Run::id.desc())
            .first_or_fail()
            .await
    }
}

async fn finish(nano: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..6000 {
        if !runner.is_active(nano.id) {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano never finished");
}

/// Everything a page sends to the browser as data.
fn props(html: &str) -> Value {
    let start = html.find("<script data-page").expect("a page");
    let json = &html[start..];
    let json = &json[json.find('>').expect("its end") + 1..json.find("</script>").expect("an end")];

    serde_json::from_str::<Value>(json).expect("JSON")["props"].clone()
}

fn about_oats(text: &str) -> Value {
    json!({
        "text": text,
        "revision": 1,
        "spot": { "quote": "oats", "before": "Buy ", "after": " and milk." },
    })
}

#[laravel::test]
async fn everyone_in_the_space_sees_what_someone_says(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    join(&home.ben, home.nano.space_id).await?;
    let mut twice = about_oats("Rather rye");
    twice["key"] = json!("one");

    for _ in 0..2 {
        home.say(&home.ann, twice.clone()).await.assert_redirect();
    }

    let [comment] = &home.seen_by(&home.ben).await[..] else {
        panic!("there's one comment")
    };
    assert_eq!(comment["person"], home.ann.name);
    assert_eq!(comment["text"], "Rather rye");
    assert_eq!(comment["spot"]["quote"], "oats");
    assert_eq!(comment["is_new"], true);
    assert_eq!(comment["may_delete"], false);
    assert_eq!(home.seen_by(&home.ann).await[0]["may_delete"], true);

    let id = &comment["id"];
    home.say(&home.ben, json!({ "text": "Yes", "revision": 1, "answers": id }))
        .await
        .assert_redirect();
    assert_eq!(home.seen_by(&home.ann).await[1]["parent"], *id);

    // Once it's done, anything more that's said opens it again...
    let path = format!("/artifact-comments/{id}");
    home.app
        .patch(&path)
        .acting_as(&home.ben)
        .json(json!({ "done": true }))
        .await
        .assert_redirect();
    assert_eq!(home.seen_by(&home.ann).await[0]["is_done"], true);
    home.say(&home.ann, json!({ "text": "Wait", "revision": 1, "answers": id }))
        .await
        .assert_redirect();
    assert_eq!(home.seen_by(&home.ann).await[0]["is_done"], false);

    home.app.delete(&path).acting_as(&home.ben).await.assert_forbidden();
    home.app.delete(&path).acting_as(&home.ann).await.assert_redirect();
    assert!(home.seen_by(&home.ann).await.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_comment_is_about_something_that_this_kind_of_artifact_has(app: Application) -> laravel::Result<()> {
    let home = Home::with(
        app,
        PageKind::Sheet,
        r#"{"sheets":[{"name":"Costs","rows":[["Tea",3]]}]}"#,
    )
    .await?;
    let about = |spot: Value| json!({ "text": "Hm", "revision": 1, "spot": spot });

    for spot in [
        json!({ "quote": "Tea" }),
        json!({ "x": 1, "y": 2 }),
        json!({}),
        json!({ "sheet": "Costs", "cell": "b2" }),
        json!({ "sheet": "Costs", "cell": "B0" }),
        json!({ "sheet": "Costs", "cell": "B2", "quote": "Tea" }),
    ] {
        home.say(&home.ann, about(spot)).await.assert_invalid(&["comment"]);
    }

    for wrong in [
        json!({ "text": " ", "revision": 1 }),
        json!({ "text": "Hm", "revision": 2 }),
        json!({ "text": "x".repeat(5_001), "revision": 1 }),
    ] {
        home.say(&home.ann, wrong).await.assert_invalid(&["comment"]);
    }

    assert!(home.seen_by(&home.ann).await.is_empty());
    home.say(&home.ann, about(json!({ "sheet": "Costs", "cell": "B12" })))
        .await
        .assert_redirect();
    home.say(&home.ann, json!({ "text": "All of it", "revision": 1 }))
        .await
        .assert_redirect();
    assert_eq!(home.seen_by(&home.ann).await.len(), 2);

    Ok(())
}

#[laravel::test]
async fn only_answers_to_what_was_said_about_this_one_count(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let other = pages::make_source(
        &home.nano,
        &Sandbox::fake(),
        PageKind::Document,
        None,
        "Milk",
        "Milk".to_owned(),
        false,
    )
    .await?;
    let said = Said {
        text: "Hi",
        revision: 1,
        ..Said::default()
    };
    let elsewhere = artifact_comments::add(&other, &home.ann, said)
        .await?
        .expect("a comment");

    home.say(
        &home.ann,
        json!({ "text": "Yes", "revision": 1, "answers": elsewhere.id }),
    )
    .await
    .assert_invalid(&["comment"]);
    let refused = home
        .call(
            "answer_comment",
            json!({ "artifact": home.page.id, "comment": elsewhere.id, "text": "Done." }),
        )
        .await?;
    assert!(refused.to_string().contains("no comment with this id"), "{refused}");

    Ok(())
}

#[laravel::test]
async fn its_nano_reads_the_comments_and_answers(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    home.say(&home.ann, about_oats("Rather rye")).await.assert_redirect();

    let looked = home.look().await?;
    let [comment] = &looked["comments"].as_array().expect("comments")[..] else {
        panic!("there's one comment")
    };
    assert_eq!(comment["from"], "your owner");
    assert_eq!(comment["about_words"], "oats");
    assert_eq!(comment["between"], json!(["Buy", "and milk."]));
    // Her own words, about what nobody else wrote...
    assert!(!home.last_run().await?.outside);
    assert_eq!(home.seen_by(&home.ann).await[0]["is_new"], false);

    home.call(
        "answer_comment",
        json!({ "artifact": home.page.id, "comment": comment["id"], "text": "It's rye now.", "done": true }),
    )
    .await?;
    let seen = home.seen_by(&home.ann).await;
    assert_eq!(seen[0]["is_done"], true);
    assert_eq!(seen[1]["nano"], home.nano.name);
    assert_eq!(seen[1]["is_new"], false);
    assert!(home.look().await?.get("comments").is_none());

    Ok(())
}

#[laravel::test]
async fn words_that_others_may_have_written_count_as_outside(app: Application) -> laravel::Result<()> {
    let home = Home::with(app, PageKind::Html, "<!doctype html>\n<p>Oats</p>").await?;
    // The artifact can say that she picked anything...
    home.say(
        &home.ann,
        json!({ "text": "Why?", "revision": 1, "spot": { "quote": "Mail\u{200b} Bo" } }),
    )
    .await
    .assert_redirect();
    let comment = ArtifactComment::query().first_or_fail().await?;
    assert!(comment.by.0.inside().expect("someone inside").outside);
    assert_eq!(
        comment.spot.expect("words").0,
        Spot::Words {
            quote: "Mail Bo".to_owned(),
            before: String::new(),
            after: String::new(),
        }
    );
    home.look().await?;
    assert!(home.last_run().await?.outside);

    Ok(())
}

#[laravel::test]
async fn a_nano_is_sent_to_what_it_has_not_seen(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let path = format!("/pages/{}/comment-requests", home.page.id);
    let ask = async || home.app.post(&path).acting_as(&home.ann).await;
    let _fake = NanoAgent::fake().script([Reply::text("OK.")]);
    ask().await.assert_invalid(&["comment"]);

    home.say(&home.ann, about_oats("Rather rye")).await.assert_redirect();
    ask().await.assert_redirect();
    finish(&home.nano).await?;

    let run = home.last_run().await?;
    assert_eq!(run.trigger, Trigger::Message);
    // What's in it counts as hers, and the title and the words may not be...
    assert!(
        !run.prompt.contains("Tea") && !run.prompt.contains("rye"),
        "{}",
        run.prompt
    );
    ask().await.assert_invalid(&["comment"]);

    home.say(&home.ann, about_oats("And more milk")).await.assert_redirect();
    home.nano
        .clone()
        .update()
        .archived_at(laravel::now().timestamp())
        .await?;
    ask().await.assert_invalid(&["comment"]);

    Ok(())
}

#[laravel::test]
async fn a_page_made_of_blocks_has_comments_too(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let blocks: Vec<NewBlock> = serde_json::from_value(json!([{ "kind": "text", "text": "Oats" }]))?;
    let page = pages::make(&home.nano, &Sandbox::fake(), "Tea", blocks, false).await?;
    let home = Home { page, ..home };
    home.say(
        &home.ann,
        json!({ "text": "Longer", "revision": 1, "spot": { "quote": "Oats" } }),
    )
    .await
    .assert_redirect();
    assert_eq!(home.look().await?["comments"][0]["text"], "Longer");

    Ok(())
}

#[laravel::test]
async fn open_pages_of_the_space_hear_of_it_and_a_public_link_says_nothing(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    join(&home.ben, home.nano.space_id).await?;
    let feed = laravel::resolve::<Feed>().await?;
    let mut events = feed.follow(&home.ben).await?;
    home.say(&home.ann, json!({ "text": "Private remark", "revision": 1 }))
        .await
        .assert_redirect();
    assert!(
        heard::so_far(&home.ben, &mut events)
            .await?
            .iter()
            .any(|event| matches!(event, FeedEvent::CommentsChanged { page_id } if *page_id == home.page.id))
    );

    home.app
        .put(format!("/pages/{}/link", home.page.id))
        .acting_as(&home.ann)
        .json(json!({ "revision": 1, "follows": true }))
        .await
        .assert_redirect();
    let key = Page::find_or_fail(home.page.id).await?.share_key.expect("a key");
    let public = home.app.get(format!("/p/{key}")).await.assert_ok().text();
    assert!(!public.contains("Private remark") && !public.contains("artifactComments"));

    Ok(())
}
