//! Guests who decide about the other guests of an artifact.

use std::time::Duration;

use app::actions::guests::{self, Following, Joined, Terms, Visit};
use app::actions::nanos::open_conversation;
use app::actions::{invites, members, pages};
use app::ai::NanoAgent;
use app::models::{GuestLink, GuestRole, Nano, Page, PageGuest, PageKind, Run, SpaceMember, User};
use app::services::feed::FeedEvent;
use app::services::sandbox::Sandbox;
use app::testing::{join, login};
use laravel::ai::Agent;
use laravel::testing::prelude::*;
use laravel::testing::{TestRequest, TestResponse};
use serde_json::Value;

/// How long something may take to arrive.
const IN_TIME: Duration = Duration::from_secs(10);

struct Home {
    app: Application,
    ann: User,
    ben: User,
    nano: Nano,
    page: Page,
}

struct Joiner {
    id: u64,
    token: String,
}

impl Home {
    async fn new(app: Application) -> laravel::Result<Self> {
        app.swap(Sandbox::fake());
        let ann = User::factory().create().await?;
        let ben = User::factory().create().await?;
        let nano = Nano::factory().of(&ann).create().await?;
        open_conversation(&nano).await?;
        join(&ben, nano.space_id).await?;
        let page = make(&nano, "Trip").await?;

        Ok(Self {
            app,
            ann,
            ben,
            nano,
            page,
        })
    }

    async fn come_in(&self, link: &str, name: &str) -> laravel::Result<Option<Joiner>> {
        let Joined::In(token) = guests::join(self.page.id, &invites::hash(link), name).await? else {
            return Ok(None);
        };
        let (Visit { guest, .. }, _) = guests::let_in(self.page.id, &token).await?.expect("a guest");

        Ok(Some(Joiner { id: guest.id, token }))
    }

    /// Someone that one of these people invited.
    async fn joiner(&self, by: &User, name: &str, role: GuestRole) -> laravel::Result<Joiner> {
        let first = if role == GuestRole::Admin {
            GuestRole::Editor
        } else {
            role
        };
        let (_, link) = guests::invite(&self.page, &login(), by, terms(first))
            .await?
            .expect("a link");
        let joiner = self.come_in(&link, name).await?.expect("a link that works");

        if role == GuestRole::Admin {
            guests::change_role(&self.guest(&joiner).await?, &login(), by, role).await?;
        }

        Ok(joiner)
    }

    async fn guest(&self, joiner: &Joiner) -> laravel::Result<PageGuest> {
        PageGuest::find_or_fail(joiner.id).await
    }

    fn at(&self, path: &str) -> String {
        format!("/guest/{}{path}", self.page.id)
    }

    async fn send(&self, by: &Joiner, request: TestRequest, body: Value) -> TestResponse {
        request.cookie("guest", &by.token).json(body).await
    }

    async fn ask_for_link(&self, by: &Joiner, role: &str) -> TestResponse {
        let body = json!({ "role": role, "days": 7, "most_uses": 1 });

        self.send(by, self.app.post(self.at("/links")), body).await
    }

    /// The token of a link that a guest made.
    async fn link(&self, by: &Joiner, role: &str) -> String {
        let made = self.ask_for_link(by, role).await.assert_ok().json();
        let link = made["link"].as_str().expect("a link");

        link.split_once('#').expect("a token").1.to_owned()
    }

    async fn give(&self, by: &Joiner, to: &Joiner, role: &str) -> TestResponse {
        let request = self.app.patch(self.at(&format!("/guests/{}", to.id)));

        self.send(by, request, json!({ "role": role })).await
    }

    async fn managed(&self, by: &Joiner) -> Value {
        let html = self.app.get(self.at("")).cookie("guest", &by.token).await.text();

        props(&html)["managed"].clone()
    }

    async fn follow(&self, by: &Joiner) -> laravel::Result<Following> {
        let (visit, _) = guests::let_in(self.page.id, &by.token).await?.expect("a guest");

        visit.follow().await
    }
}

async fn make(nano: &Nano, title: &str) -> laravel::Result<Page> {
    let source = "<!doctype html><p>Hi</p>".to_owned();

    pages::make_source(nano, &Sandbox::fake(), PageKind::Html, None, title, source, false).await
}

const fn terms(role: GuestRole) -> Terms {
    Terms {
        role,
        days: Some(7),
        most_uses: Some(1),
    }
}

/// Everything a page sends to the browser as data.
fn props(html: &str) -> Value {
    let start = html.find("<script data-page").expect("a page");
    let json = &html[start..];
    let json = &json[json.find('>').expect("its end") + 1..json.find("</script>").expect("an end")];

    serde_json::from_str::<Value>(json).expect("JSON")["props"].clone()
}

#[laravel::test]
async fn an_admin_invites_others_at_the_cost_of_whoever_made_them_one(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let ada = home.joiner(&home.ann, "Ada", GuestRole::Editor).await?;
    let admin = home
        .app
        .patch(format!("/guests/{}", ada.id))
        .acting_as(&home.ben)
        .json(json!({ "role": "admin" }))
        .await;
    // Ben is in the space, and didn't hire the nano...
    admin.assert_forbidden();
    guests::change_role(&home.guest(&ada).await?, &login(), &home.ben, GuestRole::Admin).await?;

    let token = home.link(&ada, "participant").await;
    let hash = invites::hash(&token);
    let offer = serde_json::to_value(guests::offer(home.page.id, &hash).await?)?;
    assert_eq!(offer["guest"], "Ada");
    assert_eq!(offer["inviter"], home.ben.name);

    let mia = home.come_in(&token, "Mia").await?.expect("a link that works");
    let guest = home.guest(&mia).await?;
    assert_eq!(guest.invited_by, Some(home.ben.id));
    assert_eq!(guest.let_in_by, Some(ada.id));

    // People in the space see who let them in, and who pays...
    let html = home
        .app
        .get(format!("/pages/{}", home.page.id))
        .acting_as(&home.ann)
        .await
        .text();
    let all = &props(&html)["page"]["from_outside"]["guests"];
    let card = all
        .as_array()
        .expect("guests")
        .iter()
        .find(|card| card["name"] == "Mia");
    let card = card.expect("a card");
    assert_eq!(card["let_in_by"], "Ada");
    assert_eq!(card["payer"], home.ben.name);

    // And they stay when the one who invited them goes...
    guests::remove(&home.guest(&ada).await?).await?;
    assert_eq!(home.guest(&mia).await?.let_in_by, None);

    Ok(())
}

#[laravel::test]
async fn nobody_from_outside_makes_an_admin(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let ada = home.joiner(&home.ann, "Ada", GuestRole::Admin).await?;
    let mia = home.joiner(&home.ann, "Mia", GuestRole::Viewer).await?;

    assert!(!home.ask_for_link(&ada, "admin").await.status().is_success());
    home.give(&ada, &mia, "admin").await.assert_forbidden();
    assert_eq!(home.guest(&mia).await?.role, GuestRole::Viewer);

    // Not even with a link that someone in the space makes, because nobody knows who opens that...
    let asked = home
        .app
        .post(format!("/pages/{}/guest-links", home.page.id))
        .acting_as(&home.ann)
        .json(json!({ "role": "admin", "days": 7, "most_uses": 1 }))
        .await;
    assert!(!asked.status().is_success());
    assert_eq!(
        GuestLink::query()
            .filter(GuestLink::role.eq(GuestRole::Admin))
            .count()
            .await?,
        0
    );

    Ok(())
}

#[laravel::test]
async fn an_admin_decides_about_the_others_but_not_about_admins(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let ada = home.joiner(&home.ann, "Ada", GuestRole::Admin).await?;
    let eve = home.joiner(&home.ann, "Eve", GuestRole::Admin).await?;
    let mia = home.joiner(&home.ann, "Mia", GuestRole::Viewer).await?;

    home.give(&ada, &mia, "editor").await.assert_redirect();
    assert_eq!(home.guest(&mia).await?.role, GuestRole::Editor);

    for admin in [&ada, &eve] {
        home.give(&ada, admin, "viewer").await.assert_forbidden();
        let request = home.app.delete(home.at(&format!("/guests/{}", admin.id)));
        home.send(&ada, request, json!({})).await.assert_forbidden();
    }

    // Someone who was removed is out at once...
    let request = home.app.delete(home.at(&format!("/guests/{}", mia.id)));
    home.send(&ada, request, json!({})).await.assert_redirect();
    let opened = home.app.get(home.at("")).cookie("guest", &mia.token).await;
    opened.assert_not_found();

    // And nothing of another artifact is theirs to decide...
    let other = make(&home.nano, "Salaries").await?;
    let (link, token) = guests::invite(&other, &login(), &home.ann, terms(GuestRole::Viewer))
        .await?
        .expect("a link");
    let Joined::In(_) = guests::join(other.id, &invites::hash(&token), "Otto").await? else {
        panic!("the link didn't work");
    };
    let otto = PageGuest::query()
        .filter(PageGuest::page_id.eq(other.id))
        .first_or_fail()
        .await?;

    for path in [format!("/guests/{}", otto.id), format!("/links/{link}")] {
        let answer = home.send(&ada, home.app.delete(home.at(&path)), json!({})).await;
        answer.assert_not_found();
    }

    let request = home.app.patch(home.at(&format!("/guests/{}", otto.id)));
    home.send(&ada, request, json!({ "role": "editor" }))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn only_an_admin_sees_the_others(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let ada = home.joiner(&home.ann, "Ada", GuestRole::Admin).await?;
    let mia = home.joiner(&home.ann, "Mia", GuestRole::Editor).await?;
    assert_eq!(home.managed(&mia).await, Value::Null);

    let managed = home.managed(&ada).await;
    assert_eq!(managed["payer"], home.ann.name);
    let guests = managed["guests"].as_array().expect("guests");
    assert_eq!(guests.len(), 2);

    // Who they are and what they may do, and nothing of what they wrote...
    for guest in guests {
        let fields: Vec<_> = guest.as_object().expect("a guest").keys().collect();
        assert_eq!(fields, ["id", "name", "role", "last_seen_at", "link_id", "is_me"]);
    }

    Ok(())
}

#[laravel::test]
async fn what_an_admin_could_do_ends_with_their_role(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let ada = home.joiner(&home.ann, "Ada", GuestRole::Admin).await?;
    let token = home.link(&ada, "viewer").await;
    let (visit, _) = guests::let_in(home.page.id, &ada.token).await?.expect("a guest");

    guests::change_role(&home.guest(&ada).await?, &login(), &home.ann, GuestRole::Editor).await?;
    assert!(home.come_in(&token, "Mia").await?.is_none());
    home.ask_for_link(&ada, "viewer").await.assert_forbidden();

    // Also for what was on its way while it changed...
    assert!(visit.invite(terms(GuestRole::Viewer)).await.is_err());
    assert!(visit.delete().await.is_err());
    assert_eq!(
        GuestLink::query()
            .filter(!GuestLink::guest_id.is_null())
            .count()
            .await?,
        0
    );

    // And with them, if they go by themselves...
    guests::change_role(&home.guest(&ada).await?, &login(), &home.ann, GuestRole::Admin).await?;
    let token = home.link(&ada, "viewer").await;
    let (visit, _) = guests::let_in(home.page.id, &ada.token).await?.expect("a guest");
    guests::leave(&visit.guest).await?;
    assert!(home.come_in(&token, "Mia").await?.is_none());

    Ok(())
}

#[laravel::test]
async fn without_someone_who_pays_an_admin_lets_nobody_write(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let mia = home.joiner(&home.ann, "Mia", GuestRole::Viewer).await?;
    let ada = home.joiner(&home.ben, "Ada", GuestRole::Admin).await?;
    let token = home.link(&ada, "participant").await;
    let ben = SpaceMember::query()
        .filter(SpaceMember::user_id.eq(home.ben.id))
        .filter(SpaceMember::space_id.eq(home.nano.space_id))
        .first_or_fail()
        .await?;
    members::remove(&ben, &home.ann).await?;

    assert!(home.come_in(&token, "Otto").await?.is_none());
    assert_eq!(home.managed(&ada).await["payer"], Value::Null);
    assert!(!home.ask_for_link(&ada, "viewer").await.status().is_success());
    home.give(&ada, &mia, "participant").await.assert_forbidden();
    assert_eq!(home.guest(&mia).await?.role, GuestRole::Viewer);

    // Until someone in the space takes them over...
    guests::change_role(&home.guest(&ada).await?, &login(), &home.ann, GuestRole::Editor).await?;
    guests::change_role(&home.guest(&ada).await?, &login(), &home.ann, GuestRole::Admin).await?;
    assert_eq!(home.guest(&ada).await?.invited_by, Some(home.ann.id));
    home.give(&ada, &mia, "participant").await.assert_redirect();

    Ok(())
}

#[laravel::test]
async fn whoever_an_admin_lets_write_is_paid_for_by_the_same_person(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Hi.".to_owned());
    let ada = home.joiner(&home.ben, "Ada", GuestRole::Admin).await?;
    let mia = home.joiner(&home.ann, "Mia", GuestRole::Viewer).await?;

    home.give(&ada, &mia, "participant").await.assert_redirect();
    assert_eq!(home.guest(&mia).await?.invited_by, Some(home.ben.id));

    let request = home.app.post(home.at("/messages"));
    home.send(&mia, request, json!({ "text": "Hi" }))
        .await
        .assert_redirect();
    assert_eq!(Run::query().first_or_fail().await?.user_id, home.ben.id);

    Ok(())
}

#[laravel::test]
async fn an_admin_deletes_it_for_everyone(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let ada = home.joiner(&home.ann, "Ada", GuestRole::Admin).await?;
    let mia = home.joiner(&home.ann, "Mia", GuestRole::Editor).await?;
    let mut open = home.follow(&mia).await?;

    let request = home.app.delete(home.at("/artifact"));
    home.send(&mia, request, json!({})).await.assert_forbidden();
    let request = home.app.delete(home.at("/artifact"));
    let gone = home.send(&ada, request, json!({})).await;
    assert!(
        gone.header("location")
            .is_some_and(|to| to.ends_with("/join?after=deleting"))
    );
    assert!(Page::find(home.page.id).await?.is_none());
    assert_eq!(PageGuest::query().count().await?, 0);

    // Nobody hears more of it than that it's over...
    while let Some(event) = tokio::time::timeout(IN_TIME, open.next()).await.expect("an event")? {
        assert!(matches!(event, FeedEvent::GuestsChanged { .. }), "{event:?}");
    }

    let answer = home
        .app
        .get(format!("/pages/{}", home.page.id))
        .acting_as(&home.ann)
        .await;
    answer.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn an_admins_page_hears_of_the_others(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let ada = home.joiner(&home.ann, "Ada", GuestRole::Admin).await?;
    let mut open = home.follow(&ada).await?;
    home.joiner(&home.ann, "Mia", GuestRole::Viewer).await?;

    let event = tokio::time::timeout(IN_TIME, open.next()).await.expect("an event")?;
    assert!(matches!(event, Some(FeedEvent::GuestsChanged { page_id }) if page_id == home.page.id));

    Ok(())
}
