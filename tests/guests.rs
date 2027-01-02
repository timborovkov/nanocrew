//! People from outside a space who join one artifact with a link.

use std::collections::BTreeSet;
use std::time::Duration;

use app::actions::artifact_data::{self, Change, Part};
use app::actions::guests::{self, Following, Joined, MAX_GUESTS, Terms, Visit};
use app::actions::nanos::open_conversation;
use app::actions::{invites, members, pages, spaces};
use app::models::{ArtifactEntry, GuestLink, GuestRole, Nano, Page, PageGuest, PageKind, SpaceMember, User};
use app::services::feed::{Audience, Feed, FeedEvent};
use app::services::sandbox::Sandbox;
use app::testing::{join, login};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
#[path = "support/heard.rs"]
mod heard;

const APP: &str = "<!doctype html><p id=\"votes\"></p><script>nanocrew.shared.get('votes')</script>";

/// An artifact in a space with two people, and a second one that nobody from outside was ever given.
struct Home {
    app: Application,
    ann: User,
    ben: User,
    nano: Nano,
    page: Page,
    other: Page,
}

/// Someone who joined, and what their browser holds.
struct Joiner {
    guest: PageGuest,
    token: String,
}

impl Home {
    async fn new(app: Application) -> laravel::Result<Self> {
        let ann = User::factory().create().await?;
        let ben = User::factory().create().await?;
        let nano = Nano::factory().of(&ann).create().await?;
        open_conversation(&nano).await?;
        join(&ben, nano.space_id).await?;
        let page = make(&nano, "Trip").await?;
        let other = make(&nano, "Salaries").await?;

        Ok(Self {
            app,
            ann,
            ben,
            nano,
            page,
            other,
        })
    }

    async fn link(&self, terms: Terms) -> laravel::Result<String> {
        let (_, token) = guests::invite(&self.page, &login(), &self.ann, terms)
            .await?
            .expect("a link");

        Ok(token)
    }

    async fn joiner(&self, name: &str, role: GuestRole) -> laravel::Result<Joiner> {
        let link = self.link(for_one(role)).await?;
        let Joined::In(token) = guests::join(self.page.id, &invites::hash(&link), name).await? else {
            panic!("the link didn't work");
        };
        let (Visit { guest, .. }, _) = guests::let_in(self.page.id, &token).await?.expect("a guest");

        Ok(Joiner { guest, token })
    }

    async fn open(&self, by: &Joiner) -> TestResponse {
        self.app
            .get(format!("/guest/{}", self.page.id))
            .cookie("guest", &by.token)
            .await
    }

    async fn put(&self, by: &Joiner, scope: &str, changes: Value) -> TestResponse {
        self.app
            .put(format!("/guest/{}/data", self.page.id))
            .cookie("guest", &by.token)
            .json(json!({ "scope": scope, "changes": changes }))
            .await
    }

    async fn follow(&self, by: &Joiner) -> laravel::Result<Following> {
        let (visit, _) = guests::let_in(self.page.id, &by.token).await?.expect("a guest");

        visit.follow().await
    }
}

async fn make(nano: &Nano, title: &str) -> laravel::Result<Page> {
    pages::make_source(
        nano,
        &Sandbox::fake(),
        PageKind::Html,
        None,
        title,
        APP.to_owned(),
        false,
    )
    .await
}

const fn for_one(role: GuestRole) -> Terms {
    Terms {
        role,
        days: Some(7),
        most_uses: Some(1),
    }
}

fn change(key: &str, value: &str) -> Change {
    Change {
        key: key.to_owned(),
        value: Some(value.to_owned()),
        seen: Some(0),
    }
}

/// Everything a page sends to the browser as data.
fn props(html: &str) -> Value {
    let start = html.find("<script data-page").expect("a page");
    let json = &html[start..];
    let json = &json[json.find('>').expect("its end") + 1..json.find("</script>").expect("an end")];

    serde_json::from_str::<Value>(json).expect("JSON")["props"].clone()
}

async fn next(events: &mut Following) -> laravel::Result<Option<FeedEvent>> {
    tokio::time::timeout(heard::IN_TIME, events.next())
        .await
        .expect("an event")
}

#[laravel::test]
async fn someone_joins_with_a_link_and_only_a_name(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let id = home.page.id;
    let made = home
        .app
        .post(format!("/pages/{id}/guest-links"))
        .acting_as(&home.ann)
        .json(json!({ "role": "participant", "days": 7, "most_uses": 1 }))
        .await
        .assert_ok()
        .json();
    let link = made["link"].as_str().expect("a link");
    let (address, token) = link.split_once('#').expect("a token that no server logs");
    assert!(address.ends_with(&format!("/guest/{id}/join")));

    // The token is in nothing that's kept...
    let saved = GuestLink::query().first_or_fail().await?;
    assert_eq!(saved.token_hash, invites::hash(token));
    let seen = home.app.get(format!("/pages/{id}")).acting_as(&home.ann).await.text();
    assert!(!seen.contains(token));

    let opened = home
        .app
        .post(format!("/guest/{id}/join"))
        .json(json!({ "token": token }))
        .await;
    let offer = props(
        &home
            .app
            .get(format!("/guest/{id}/join"))
            .with_cookies_from(&opened)
            .await
            .text(),
    );
    assert_eq!(
        offer["offer"],
        json!({ "title": "Trip", "inviter": home.ann.name, "guest": null, "role": "participant" })
    );

    let joined = home
        .app
        .post(format!("/guest/{id}"))
        .with_cookies_from(&opened)
        .json(json!({ "name": "Mia" }))
        .await;
    let cookie = joined
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|header| header.to_str().ok())
        .find(|header| header.starts_with("guest="))
        .expect("a cookie of their own")
        .to_lowercase();
    // For this artifact alone, out of reach of scripts, and for 400 days...
    assert!(cookie.contains(&format!("path=/guest/{id};")) || cookie.ends_with(&format!("path=/guest/{id}")));
    assert!(cookie.contains("httponly") && cookie.contains("max-age=34560000"));

    let page = home.app.get(format!("/guest/{id}")).with_cookies_from(&joined).await;
    page.assert_ok();
    assert_eq!(
        props(&page.text())["guest"],
        json!({ "name": "Mia", "role": "participant" })
    );

    // It was for one person, and the same browser is in already...
    let again = home
        .app
        .get(format!("/guest/{id}/join"))
        .with_cookies_from(&joined)
        .await;
    assert!(
        again
            .header("location")
            .is_some_and(|to| to.ends_with(&format!("/guest/{id}/app")))
    );
    assert!(guests::offer(id, &invites::hash(token)).await?.is_none());
    assert_eq!(PageGuest::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_guest_gets_nothing_but_the_artifact(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    // Said before anyone was invited...
    home.app
        .post(format!("/pages/{}/comments", home.page.id))
        .acting_as(&home.ben)
        .json(json!({ "text": "Too dear, ask Ben", "revision": 1 }))
        .await
        .assert_redirect();
    assert_eq!(app::models::ArtifactComment::query().count().await?, 1);

    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let vera = home.joiner("Vera", GuestRole::Viewer).await?;
    home.joiner("Otto", GuestRole::Viewer).await?;
    artifact_data::save(
        &home.page,
        Part::Own((&home.ann).into()),
        vec![change("note", "\"Ann's own\"")],
    )
    .await?
    .expect("saved");
    artifact_data::save(&home.page, Part::Shared, vec![change("votes", "3")])
        .await?
        .expect("saved");

    let response = home.open(&mia).await;
    response.assert_ok();
    let (text, props) = (response.text(), props(&response.text()));
    let names: Vec<_> = props.as_object().expect("props").keys().map(String::as_str).collect();

    // A new prop here has to be something that anyone with a link may know...
    for name in &names {
        assert!(
            [
                // What it’s called on a home screen...
                "app",
                "appName",
                "artifactComments",
                "artifactData",
                "errors",
                "guest",
                "guestChat",
                "head",
                // Only for a guest who decides about the others...
                "managed",
                "page",
                "shown",
                "versions"
            ]
            .contains(name),
            "{name}"
        );
    }

    assert_eq!(props["versions"], Value::Null);
    assert_eq!(props["managed"], Value::Null);

    // Whoever may write to the nano hears who answers and who pays. Nobody else does...
    let looked = home.open(&vera).await.text();
    assert!(!looked.contains(&home.ann.name) && !looked.contains(&home.nano.name));

    for secret in [
        home.ann.email.as_str(),
        home.ben.name.as_str(),
        "Ann's own",
        "Otto",
        "Salaries",
        "Too dear",
    ] {
        assert!(!text.contains(secret), "a guest sees {secret}");
    }

    // Nor how many versions there were...
    let shown: BTreeSet<_> = props["shown"].as_object().expect("an artifact").keys().collect();
    let expected = [
        "blocks",
        "can_show",
        "inlined",
        "misses_libraries",
        "saved_at",
        "source",
    ]
    .map(str::to_owned);
    assert!(shown.into_iter().eq(&expected), "{}", props["shown"]);
    assert_eq!(props["artifactData"]["shared"]["votes"]["value"], "3");
    assert_eq!(props["artifactData"]["mine"], json!({}));

    // Nobody keeps a copy, and its address goes to no other site...
    assert_eq!(response.header("cache-control"), Some("no-store"));
    assert_eq!(response.header("referrer-policy"), Some("no-referrer"));
    assert!(
        response
            .header("content-security-policy")
            .is_some_and(|policy| policy.starts_with("default-src 'none'"))
    );

    // Their token is for this artifact alone...
    for path in [
        format!("/guest/{}", home.other.id),
        format!("/guest/{}/feed", home.other.id),
        "/guest/999999".to_owned(),
        "/guest/none".to_owned(),
    ] {
        home.app.get(path).cookie("guest", &mia.token).await.assert_not_found();
    }

    // And it signs nobody in...
    for path in [
        format!("/pages/{}", home.page.id),
        format!("/nanos/{}", home.nano.id),
        "/".to_owned(),
    ] {
        let status = home.app.get(path).cookie("guest", &mia.token).await.status().as_u16();
        assert_ne!(status, 200);
    }

    Ok(())
}

#[laravel::test]
async fn a_viewer_changes_nothing(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let otto = home.joiner("Otto", GuestRole::Viewer).await?;

    for scope in ["shared", "mine"] {
        home.put(&otto, scope, json!([{ "key": "votes", "value": "9", "version": 0 }]))
            .await
            .assert_forbidden();
    }

    assert_eq!(ArtifactEntry::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_participant_uses_it_and_has_a_part_of_their_own(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let noah = home.joiner("Noah", GuestRole::Participant).await?;

    // The same key three times, and none of them is another's...
    for (scope, by, value) in [("shared", &mia, "1"), ("mine", &mia, "2"), ("mine", &noah, "3")] {
        home.put(by, scope, json!([{ "key": "votes", "value": value, "version": 0 }]))
            .await
            .assert_redirect();
    }

    let data = |response: TestResponse| props(&response.text())["artifactData"].clone();
    let hers = data(home.open(&mia).await);
    let his = data(home.open(&noah).await);
    assert_eq!(hers["shared"]["votes"]["value"], "1");
    assert_eq!(hers["mine"]["votes"]["value"], "2");
    assert_eq!(his["shared"]["votes"]["value"], "1");
    assert_eq!(his["mine"]["votes"]["value"], "3");

    // For everyone else, only the shared one is there. That goes for a nano too, which reads the same...
    let shared = artifact_data::entries(&home.page, Part::Shared).await?;
    assert_eq!(shared.len(), 1);
    assert_eq!(shared["votes"].value, "1");
    let anns = artifact_data::entries(&home.page, Part::Own((&home.ann).into())).await?;
    assert!(anns.is_empty());

    // Someone else was first...
    home.put(&noah, "shared", json!([{ "key": "votes", "value": "5", "version": 0 }]))
        .await
        .assert_unprocessable();

    // Deleting what's shared leaves what's only theirs...
    artifact_data::clear(&home.page, Part::Shared).await?;
    assert_eq!(ArtifactEntry::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn ending_access_works_at_once(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    home.put(&mia, "mine", json!([{ "key": "draft", "value": "1", "version": 0 }]))
        .await
        .assert_redirect();
    let mut page = home.follow(&mia).await?;
    // Something she sent is still on its way...
    let (visit, _) = guests::let_in(home.page.id, &mia.token).await?.expect("a guest");

    home.app
        .delete(format!("/guests/{}", mia.guest.id))
        .acting_as(&home.ann)
        .await
        .assert_redirect();

    assert!(next(&mut page).await?.is_none());
    home.open(&mia).await.assert_not_found();
    home.put(&mia, "shared", json!([{ "key": "votes", "value": "1", "version": 0 }]))
        .await
        .assert_not_found();
    assert!(visit.save(Part::Shared, vec![change("votes", "1")]).await.is_err());
    assert_eq!(ArtifactEntry::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn another_role_counts_at_once(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let otto = home.joiner("Otto", GuestRole::Viewer).await?;
    let (mut hers, mut his) = (home.follow(&mia).await?, home.follow(&otto).await?);
    let (visit, _) = guests::let_in(home.page.id, &mia.token).await?.expect("a guest");

    home.app
        .patch(format!("/guests/{}", mia.guest.id))
        .acting_as(&home.ann)
        .json(json!({ "role": "viewer" }))
        .await
        .assert_redirect();

    assert!(matches!(next(&mut hers).await?, Some(FeedEvent::GuestsChanged { .. })));
    assert!(visit.save(Part::Shared, vec![change("votes", "1")]).await.is_err());

    // Nobody else hears of it...
    artifact_data::save(&home.page, Part::Shared, vec![change("votes", "1")])
        .await?
        .expect("saved");
    assert!(matches!(
        next(&mut his).await?,
        Some(FeedEvent::ArtifactDataChanged { .. })
    ));

    Ok(())
}

#[laravel::test]
async fn nobody_comes_back_with_the_link_they_had(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let id = home.page.id;
    let works = async |token: &str| {
        guests::offer(id, &invites::hash(token))
            .await
            .map(|offer| offer.is_some())
    };
    let join = async |link: &str, name: &str| {
        let Joined::In(_) = guests::join(id, &invites::hash(link), name).await? else {
            panic!("the link didn't work");
        };

        PageGuest::query()
            .filter(PageGuest::name.eq(name))
            .first_or_fail()
            .await
    };
    let for_many = Terms {
        role: GuestRole::Participant,
        days: None,
        most_uses: None,
    };
    let (removed, demoted, left) = (
        home.link(for_many).await?,
        home.link(for_many).await?,
        home.link(for_many).await?,
    );

    guests::remove(&join(&removed, "Mia").await?).await?;
    assert!(!works(&removed).await?);

    let noah = join(&demoted, "Noah").await?;
    guests::change_role(&noah, &login(), &home.ann, GuestRole::Participant).await?;
    assert!(works(&demoted).await?);
    guests::change_role(&noah, &login(), &home.ann, GuestRole::Viewer).await?;
    assert!(!works(&demoted).await?);

    // Whoever goes by themselves ends nothing for the others...
    guests::leave(&join(&left, "Otto").await?).await?;
    assert!(works(&left).await?);

    Ok(())
}

#[laravel::test]
async fn one_browser_is_one_guest(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let id = home.page.id;
    let mia = home.joiner("Mia", GuestRole::Viewer).await?;
    let link = home.link(for_one(GuestRole::Viewer)).await?;
    let opened = home
        .app
        .post(format!("/guest/{id}/join"))
        .json(json!({ "token": link }))
        .await;

    home.app
        .post(format!("/guest/{id}"))
        .with_cookies_from(&opened)
        .cookie("guest", &mia.token)
        .json(json!({ "name": "Mia again" }))
        .await
        .assert_redirect();

    assert_eq!(PageGuest::query().count().await?, 1);
    assert!(guests::offer(id, &invites::hash(&link)).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn deleting_a_nano_ends_it_for_the_guests_of_its_artifacts(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Viewer).await?;
    let mut events = home.follow(&mia).await?;
    // It looks once as it starts, so what ends it below is what it hears...
    tokio::time::timeout(Duration::from_millis(300), events.next())
        .await
        .ok();

    app::actions::nanos::retire(home.nano.clone(), &Sandbox::fake(), false).await?;

    let ended = tokio::time::timeout(Duration::from_secs(5), events.next()).await;
    assert!(ended.expect("heard at once")?.is_none());

    Ok(())
}

#[laravel::test]
async fn an_open_page_hears_only_about_its_own_artifact(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let noah = home.joiner("Noah", GuestRole::Participant).await?;
    let mut events = home.follow(&mia).await?;
    let feed = laravel::resolve::<Feed>().await?;

    feed.changed(&home.nano);
    feed.space_changed(home.nano.space_id);
    feed.tasks_changed(home.nano.space_id);
    feed.page_changed(home.nano.space_id, home.other.id);
    artifact_data::save(&home.other, Part::Shared, vec![change("votes", "1")])
        .await?
        .expect("saved");
    artifact_data::save(&home.page, Part::Own((&home.ann).into()), vec![change("votes", "1")])
        .await?
        .expect("saved");
    home.put(&noah, "mine", json!([{ "key": "votes", "value": "1", "version": 0 }]))
        .await
        .assert_redirect();
    feed.page_changed(home.nano.space_id, home.page.id);

    // All of that came first...
    let Some(FeedEvent::PageChanged { page_id }) = next(&mut events).await? else {
        panic!("something else came first");
    };
    assert_eq!(page_id, home.page.id);

    // What's their own comes to them, and a person never hears a guest...
    let mut anns = feed.follow(&home.ann).await?;
    home.put(&mia, "mine", json!([{ "key": "votes", "value": "1", "version": 0 }]))
        .await
        .assert_redirect();
    assert!(matches!(
        next(&mut events).await?,
        Some(FeedEvent::ArtifactDataChanged { .. })
    ));
    assert!(heard::so_far(&home.ann, &mut anns).await?.is_empty());
    feed.publish(Audience::Guest(mia.guest.id), FeedEvent::SharedChanged);
    assert!(heard::so_far(&home.ann, &mut anns).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_stream_says_so_once_more_and_then_ends(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Viewer).await?;
    let page = home.page.id;
    let opened = async {
        home.app
            .get(format!("/guest/{page}/feed"))
            .cookie("guest", &mia.token)
            .await
            .assert_ok()
            .text()
    };
    let ending = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        guests::remove(&mia.guest).await
    };
    let (stream, ended) = tokio::join!(opened, ending);
    ended?;

    assert!(stream.contains("connected"));
    assert!(stream.contains("guests_changed"));

    Ok(())
}

#[laravel::test]
async fn a_link_ends_by_its_date_its_uses_and_by_hand(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let id = home.page.id;
    let works = async |token: &str| {
        guests::offer(id, &invites::hash(token))
            .await
            .map(|offer| offer.is_some())
    };

    let two = home
        .link(Terms {
            most_uses: Some(2),
            ..for_one(GuestRole::Viewer)
        })
        .await?;
    for (name, comes_in) in [("Mia", true), ("Noah", true), ("Otto", false)] {
        let joined = guests::join(id, &invites::hash(&two), name).await?;
        assert_eq!(matches!(joined, Joined::In(_)), comes_in, "{name}");
    }

    let dated = home.link(for_one(GuestRole::Viewer)).await?;
    assert!(works(&dated).await?);
    GuestLink::query()
        .filter(GuestLink::token_hash.eq(invites::hash(&dated)))
        .update()
        .expires_at(Some(laravel::now().timestamp()))
        .await?;
    assert!(!works(&dated).await?);
    assert!(matches!(
        guests::join(id, &invites::hash(&dated), "Mia").await?,
        Joined::Gone
    ));

    let ended = home
        .link(Terms {
            role: GuestRole::Viewer,
            days: None,
            most_uses: None,
        })
        .await?;
    assert!(works(&ended).await?);
    // It's only for the artifact it was made for...
    assert!(guests::offer(home.other.id, &invites::hash(&ended)).await?.is_none());
    assert!(matches!(
        guests::join(home.other.id, &invites::hash(&ended), "Mia").await?,
        Joined::Gone
    ));
    let link = GuestLink::query()
        .filter(GuestLink::token_hash.eq(invites::hash(&ended)))
        .first_or_fail()
        .await?;
    home.app
        .delete(format!("/guest-links/{}", link.id))
        .acting_as(&home.ann)
        .await
        .assert_redirect();
    assert!(!works(&ended).await?);

    // Whoever came in stays...
    assert_eq!(PageGuest::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn an_artifact_has_room_for_so_many_guests(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let link = home
        .link(Terms {
            role: GuestRole::Viewer,
            days: None,
            most_uses: None,
        })
        .await?;

    for number in 0..MAX_GUESTS {
        create!(PageGuest {
            page_id: home.page.id,
            name: "Mia",
            role: GuestRole::Viewer,
            token_hash: format!("{number}"),
            last_seen_at: laravel::now(),
        })
        .await?;
    }

    let full = guests::join(home.page.id, &invites::hash(&link), "Otto").await?;
    assert!(matches!(full, Joined::Full));
    assert_eq!(GuestLink::query().first_or_fail().await?.uses, 0);

    Ok(())
}

#[laravel::test]
async fn only_who_decides_about_it_sees_the_guests(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let path = format!("/pages/{}", home.page.id);
    let page = async |user: &User| props(&home.app.get(&path).acting_as(user).await.text())["page"].clone();
    assert_eq!(page(&home.ben).await["has_guests"], false);

    home.joiner("Mia", GuestRole::Participant).await?;

    assert_eq!(page(&home.ann).await["from_outside"]["guests"][0]["name"], "Mia");
    let bens = page(&home.ben).await;
    assert_eq!(bens["has_guests"], true);
    assert_eq!(bens["from_outside"], Value::Null);

    home.app
        .post(format!("{path}/guest-links"))
        .acting_as(&home.ben)
        .json(json!({ "role": "viewer" }))
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn a_public_link_stays_as_it_was(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    artifact_data::save(&home.page, Part::Shared, vec![change("votes", "\"private\"")])
        .await?
        .expect("saved");
    app::actions::page_links::share(&home.page, &login(), 1, true).await?;
    let key = Page::find_or_fail(home.page.id).await?.share_key.expect("a key");

    // Also for someone who's a guest besides...
    let public = home.app.get(format!("/p/{key}")).cookie("guest", &mia.token).await;
    let text = public.assert_ok().text();
    assert!(!text.contains("private") && !text.contains("artifactData"));

    Ok(())
}

#[laravel::test]
async fn links_end_when_whoever_made_them_leaves_and_guests_stay(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Participant).await?;
    let link = home.link(for_one(GuestRole::Viewer)).await?;
    let member = async |user: &User| {
        SpaceMember::query()
            .filter(SpaceMember::space_id.eq(home.nano.space_id))
            .filter(SpaceMember::user_id.eq(user.id))
            .first_or_fail()
            .await
    };
    members::make_owner(&member(&home.ben).await?, &login()).await?;

    assert!(members::remove(&member(&home.ann).await?, &home.ben).await?);

    assert!(guests::offer(home.page.id, &invites::hash(&link)).await?.is_none());
    assert_eq!(GuestLink::query().count().await?, 0);
    home.open(&mia).await.assert_ok();
    assert!(PageGuest::find_or_fail(mia.guest.id).await?.invited_by.is_none());

    Ok(())
}

#[laravel::test]
async fn nothing_opens_once_the_artifact_or_its_space_is_gone(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Viewer).await?;
    let mut events = home.follow(&mia).await?;
    spaces::create("Another", &home.ann).await?;
    let space = app::models::Space::find_or_fail(home.nano.space_id).await?;

    assert!(members::delete_space(&space, &home.ann).await?);

    assert!(next(&mut events).await?.is_none());
    home.open(&mia).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn deleting_an_artifact_ends_it_for_its_guests(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Viewer).await?;
    let mut events = home.follow(&mia).await?;

    pages::delete(home.page.clone()).await?;

    assert!(next(&mut events).await?.is_none());
    assert_eq!(PageGuest::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_browser_is_forgotten_after_400_days_without_a_visit(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Viewer).await?;
    let seen = async |days: i64| {
        PageGuest::query()
            .filter(PageGuest::id.eq(mia.guest.id))
            .update()
            .last_seen_at(laravel::now().timestamp() - (days * 24).hours())
            .await
    };

    // Every visit makes the cookie last again, though not more than once a day...
    home.open(&mia).await.assert_ok().assert_cookie_missing("guest");
    seen(399).await?;
    home.open(&mia).await.assert_ok().assert_cookie("guest", &mia.token);

    seen(400).await?;
    home.open(&mia).await.assert_not_found();
    guests::forget_old().await?;
    assert_eq!(PageGuest::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_guest_can_leave(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner("Mia", GuestRole::Viewer).await?;

    home.app
        .delete(format!("/guest/{}", home.page.id))
        .cookie("guest", &mia.token)
        .await
        .assert_cookie_expired("guest");

    home.open(&mia).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_guest_sees_no_lists(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let report = create!(Page {
        nano: &home.nano,
        title: "Costs",
        revision: 2,
        preview: laravel::db::Json(Vec::new()),
        saved_at: laravel::now().timestamp(),
    })
    .await?;
    let blocks = serde_json::from_value(json!([
        { "kind": "text", "text": "Hello" },
        { "kind": "records", "title": "Secret list", "list": 1, "fields": ["f1"], "can": [], "view": "table" }
    ]))?;

    for (number, blocks) in [(1, Vec::new()), (2, blocks)] {
        create!(app::models::PageRevision {
            page_id: report.id,
            number,
            blocks: laravel::db::Json(blocks),
            pictures: laravel::db::Json(Vec::new()),
        })
        .await?;
    }

    let mut guest = home.joiner("Mia", GuestRole::Viewer).await?.guest;
    update!(guest { page_id: report.id }).await?;
    let (visit, _) = (Visit { page: report, guest }, ());
    let shown = serde_json::to_string(&visit.shown().await?.blocks.0)?;

    assert!(shown.contains("Hello") && shown.contains("private"));
    assert!(!shown.contains("Secret list"));

    Ok(())
}
