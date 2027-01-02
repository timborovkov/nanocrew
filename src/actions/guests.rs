//! People from outside a space who may open one artifact in it, without an account.
//!
//! They come with a link, and from then on their browser has a token of its own for that artifact. This is the
//! only place that says who such a token is for and what they may do. A guest is never a `Person`, so nothing
//! that works for one can be given to them by mistake.

use std::time::Duration;

use laravel::db::{self, FromRow};
use laravel::model::{create, update};
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{Instant, timeout_at};

use crate::actions::artifact_data::{self, Change, Part, Refused};
use crate::actions::devices::Login;
use crate::actions::invites::hash;
use crate::actions::{page_links, pages, spaces};
use crate::models::{GuestLink, GuestRole, Nano, Page, PageGuest, PagePicture, PageRevision, Person};
use crate::services::feed::{Audience, Envelope, Feed, FeedEvent};

/// Where guests are. The id of the artifact comes after it, and everything they may ask for after that.
pub const PATH: &str = "/guest";

/// How many links of one artifact can work at the same time, and how many guests it can have.
pub const MAX_LINKS: u64 = 20;
pub const MAX_GUESTS: u64 = 100;

const TOKEN_CHARS: usize = 43;
/// How long a browser stays signed in without opening the artifact. No browser keeps a cookie for longer.
const REMEMBERED_DAYS: i64 = 400;
/// How exact it is when someone was last there. Their cookie is made to last again just as often.
const SEEN_HOURS: i64 = 24;
/// How often an open page looks whether its guest may still be there, next to hearing of it. The space
/// it's in may have been deleted, for instance.
const LOOK_EVERY: Duration = Duration::from_secs(10);

/// What a link lets people do, and for how long.
#[derive(Clone, Copy, Debug)]
pub struct Terms {
    pub role: GuestRole,
    /// It never ends by itself without these.
    pub days: Option<u32>,
    pub most_uses: Option<u32>,
}

/// Make a link, and give back its id and token. Nothing if there are too many already.
pub async fn invite(
    page: &Page,
    login: &Login,
    by: impl Into<Person>,
    terms: Terms,
) -> laravel::Result<Option<(u64, String)>> {
    let (by, now) = (by.into(), laravel::now().timestamp());
    let token = laravel::str::random(TOKEN_CHARS);

    let saved = login
        .transaction(async || {
            forget_ended_links(Some(page.id)).await?;

            let open = GuestLink::query()
                .filter(GuestLink::page_id.eq(page.id))
                .count()
                .await?;

            if open >= MAX_LINKS {
                return Ok(None);
            }

            let link = create!(GuestLink {
                page_id: page.id,
                invited_by: by.id(),
                role: terms.role,
                token_hash: hash(&token),
                expires_at: terms.days.map(|days| now + (i64::from(days) * 24).hours()),
                most_uses: terms.most_uses,
            })
            .await?;

            Ok(Some(link.id))
        })
        .await?;

    announce(page.id).await?;

    Ok(saved.map(|id| (id, token)))
}

/// The link stops working at once. Whoever joined with it stays.
pub async fn end_link(link: GuestLink) -> laravel::Result<()> {
    let page_id = link.page_id;
    link.delete().await?;

    announce(page_id).await
}

/// What someone may do from now on, also where they have it open already. If that's less, the link they came by
/// ends too, or they could join with it again as what they were.
pub async fn change_role(guest: &PageGuest, login: &Login, role: GuestRole) -> laravel::Result<()> {
    login
        .transaction(async || {
            update!(PageGuest::query().filter(PageGuest::id.eq(guest.id)) { role }).await?;

            if !role.may_change_data()
                && let Some(link) = link_of(guest).await?
                && link.role.may_change_data()
            {
                link.delete().await?;
            }

            Ok(())
        })
        .await?;

    announce(guest.page_id).await
}

/// They're out at once, and what was only theirs is gone. What they changed for everyone stays. The link they came
/// by ends too, or they could come back with it.
pub async fn remove(guest: &PageGuest) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        if let Some(link) = link_of(guest).await? {
            link.delete().await?;
        }

        PageGuest::query().filter(PageGuest::id.eq(guest.id)).delete().await
    })
    .await?;

    announce(guest.page_id).await
}

/// They go by themselves, which ends nothing for the others.
pub async fn leave(guest: &PageGuest) -> laravel::Result<()> {
    PageGuest::query().filter(PageGuest::id.eq(guest.id)).delete().await?;

    announce(guest.page_id).await
}

async fn link_of(guest: &PageGuest) -> laravel::Result<Option<GuestLink>> {
    match guest.link_id {
        Some(id) => GuestLink::find(id).await,
        None => Ok(None),
    }
}

/// The artifacts of a nano that have guests, to tell those once it's gone.
pub async fn shared_by(nano_id: u64) -> laravel::Result<Vec<u64>> {
    #[derive(FromRow)]
    struct Found {
        page_id: u64,
    }

    let found: Vec<Found> = db::query!(
        "SELECT DISTINCT page_id FROM page_guests JOIN pages ON pages.id = page_id WHERE pages.nano_id = {nano_id}"
    )
    .select_as()
    .await?;

    Ok(found.into_iter().map(|found| found.page_id).collect())
}

/// Someone left the space, in the same transaction. Their links end, and their guests stay.
pub async fn inviter_leaves(person: Person, space_id: u64) -> laravel::Result<()> {
    let id = person.id();

    db::query!(
        "DELETE FROM guest_links WHERE invited_by = {id} AND page_id IN (
            SELECT pages.id FROM pages JOIN nanos ON nanos.id = pages.nano_id WHERE nanos.space_id = {space_id}
        )"
    )
    .delete()
    .await?;
    db::query!(
        "UPDATE page_guests SET invited_by = NULL WHERE invited_by = {id} AND page_id IN (
            SELECT pages.id FROM pages JOIN nanos ON nanos.id = pages.nano_id WHERE nanos.space_id = {space_id}
        )"
    )
    .update()
    .await?;

    Ok(())
}

/// Forget links that ended, and guests whose browsers forgot them too.
pub async fn forget_old() -> laravel::Result<()> {
    forget_ended_links(None).await?;
    PageGuest::query()
        .filter(PageGuest::last_seen_at.le(oldest()))
        .delete()
        .await?;

    Ok(())
}

async fn forget_ended_links(page_id: Option<u64>) -> laravel::Result<()> {
    let now = laravel::now().timestamp();

    db::query!(
        "DELETE FROM guest_links WHERE (expires_at <= {now} OR uses >= most_uses)
            AND ({page_id} IS NULL OR page_id = {page_id})"
    )
    .delete()
    .await?;

    Ok(())
}

/// Who may open an artifact from outside, for those who decide about it.
#[derive(Serialize)]
pub struct Shared {
    guests: Vec<GuestCard>,
    links: Vec<LinkCard>,
}

#[derive(Serialize, FromRow)]
struct GuestCard {
    id: u64,
    name: String,
    role: GuestRole,
    last_seen_at: Timestamp,
    /// What they came by, if it's still there.
    link_id: Option<u64>,
}

/// A link that still works. It can't be shown again.
#[derive(Serialize, FromRow)]
struct LinkCard {
    id: u64,
    inviter: String,
    role: GuestRole,
    created_at: Timestamp,
    expires_at: Option<Timestamp>,
    most_uses: Option<u32>,
    uses: u32,
}

pub async fn shared(page_id: u64) -> laravel::Result<Shared> {
    let (now, oldest) = (laravel::now().timestamp(), oldest());

    Ok(Shared {
        guests: db::query!(
            "SELECT id, name, role, last_seen_at, link_id FROM page_guests
            WHERE page_id = {page_id} AND last_seen_at > {oldest} ORDER BY id"
        )
        .select_as()
        .await?,
        links: db::query!(
            "SELECT guest_links.id, users.name AS inviter, role, guest_links.created_at, expires_at, most_uses, uses
            FROM guest_links JOIN users ON users.id = invited_by
            WHERE page_id = {page_id} AND (expires_at IS NULL OR expires_at > {now})
                AND (most_uses IS NULL OR uses < most_uses)
            ORDER BY guest_links.id DESC"
        )
        .select_as()
        .await?,
    })
}

/// Whether anyone from outside has it, which everyone in the space gets to know.
pub async fn has_any(page_id: u64) -> laravel::Result<bool> {
    PageGuest::query()
        .filter(PageGuest::page_id.eq(page_id))
        .filter(PageGuest::last_seen_at.gt(oldest()))
        .exists()
        .await
}

/// What someone sees before they join.
#[derive(Serialize, FromRow)]
pub struct Offer {
    title: String,
    inviter: String,
    role: GuestRole,
}

/// What a link offers, if it still works and is for this artifact.
pub async fn offer(page_id: u64, token_hash: &str) -> laravel::Result<Option<Offer>> {
    let now = laravel::now().timestamp();

    let offers: Vec<Offer> = db::query!(
        "SELECT pages.title, users.name AS inviter, guest_links.role FROM guest_links
        JOIN pages ON pages.id = guest_links.page_id
        JOIN nanos ON nanos.id = pages.nano_id
        JOIN spaces ON spaces.id = nanos.space_id
        JOIN users ON users.id = guest_links.invited_by
        JOIN space_members ON space_members.space_id = spaces.id AND space_members.user_id = users.id
        WHERE token_hash = {token_hash} AND page_id = {page_id} AND spaces.deleted_at IS NULL
            AND (expires_at IS NULL OR expires_at > {now}) AND (most_uses IS NULL OR uses < most_uses)"
    )
    .select_as()
    .await?;

    Ok(offers.into_iter().next())
}

/// What came of joining.
pub enum Joined {
    /// The token for their browser.
    In(String),
    /// The artifact has as many guests as it can.
    Full,
    /// The link doesn't work any more.
    Gone,
}

/// Let someone in by a link. Whoever comes back with the same browser is there already, and uses nothing up.
pub async fn join(page_id: u64, token_hash: &str, name: &str) -> laravel::Result<Joined> {
    let (now, oldest) = (laravel::now().timestamp(), oldest());
    let token = laravel::str::random(TOKEN_CHARS);

    let is_in = db::transaction(async |_tx| {
        // One update, so a link for one never lets in two who come at the same time...
        let claimed = db::query!(
            "UPDATE guest_links SET uses = uses + 1, updated_at = {now}
            WHERE token_hash = {token_hash} AND page_id = {page_id}
                AND (expires_at IS NULL OR expires_at > {now}) AND (most_uses IS NULL OR uses < most_uses)
                AND (
                    SELECT COUNT(*) FROM page_guests WHERE page_id = guest_links.page_id AND last_seen_at > {oldest}
                ) < {MAX_GUESTS}
                AND EXISTS (
                    SELECT 1 FROM pages JOIN nanos ON nanos.id = pages.nano_id
                    JOIN spaces ON spaces.id = nanos.space_id
                    JOIN space_members ON space_members.space_id = spaces.id
                    WHERE pages.id = guest_links.page_id AND spaces.deleted_at IS NULL
                        AND space_members.user_id = guest_links.invited_by
                )"
        )
        .update()
        .await?;

        if claimed == 0 {
            return Ok(false);
        }

        let link = GuestLink::query()
            .filter(GuestLink::token_hash.eq(token_hash))
            .first_or_fail()
            .await?;
        create!(PageGuest {
            page_id,
            link_id: link.id,
            invited_by: Some(link.invited_by),
            name,
            role: link.role,
            token_hash: hash(&token),
            last_seen_at: now,
        })
        .await?;

        Ok(true)
    })
    .await?;

    if is_in {
        announce(page_id).await?;

        return Ok(Joined::In(token));
    }

    Ok(match offer(page_id, token_hash).await? {
        Some(_) => Joined::Full,
        None => Joined::Gone,
    })
}

/// A guest who may be here, with the one artifact they may see.
#[derive(Clone, Debug)]
pub struct Visit {
    pub page: Page,
    pub guest: PageGuest,
}

/// Who a browser's token is for, if it's for this artifact and still counts. The second part says whether
/// their cookie should last from now on again.
pub async fn let_in(page_id: u64, token: &str) -> laravel::Result<Option<(Visit, bool)>> {
    let guest = PageGuest::query()
        .filter(PageGuest::page_id.eq(page_id))
        .filter(PageGuest::token_hash.eq(hash(token)))
        .first()
        .await?;
    let Some(mut visit) = visit_of(guest).await? else {
        return Ok(None);
    };
    let now = laravel::now().timestamp();
    let is_renewed = visit.guest.last_seen_at + SEEN_HOURS.hours() <= now;

    if is_renewed {
        let guest = &mut visit.guest;
        update!(guest { last_seen_at: now }).await?;
    }

    Ok(Some((visit, is_renewed)))
}

async fn visit_of(guest: Option<PageGuest>) -> laravel::Result<Option<Visit>> {
    let Some(guest) = guest.filter(|guest| guest.last_seen_at > oldest()) else {
        return Ok(None);
    };
    let Some(page) = Page::find(guest.page_id).await? else {
        return Ok(None);
    };
    let Some(nano) = Nano::find(page.nano_id).await? else {
        return Ok(None);
    };

    // A deleted space can take a while to be cleared, but nothing in it is there any more...
    Ok(spaces::exists(nano.space_id).await?.then_some(Visit { page, guest }))
}

impl Visit {
    /// What they see: always the newest version, and nothing of a list.
    pub async fn shown(&self) -> laravel::Result<PageRevision> {
        let mut revision = pages::revision(&self.page, self.page.revision)
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        page_links::hide_lists(&mut revision);

        Ok(revision)
    }

    /// A picture that's in what they see. Older versions had others.
    pub async fn picture(&self, key: &str) -> laravel::Result<PagePicture> {
        page_links::find_picture(&self.shown().await?, key).await
    }

    /// Save some of what the artifact remembers, if they still may. They may have been removed while what they sent
    /// was on its way.
    pub async fn save(&self, part: Part, changes: Vec<Change>) -> laravel::Result<Result<Vec<u64>, Refused>> {
        db::transaction(async |_tx| {
            let guest = PageGuest::find(self.guest.id)
                .await?
                .ok_or_else(|| laravel::abort(404))?;

            laravel::abort_unless(guest.role.may_change_data(), 403)?;

            Box::pin(artifact_data::save(&self.page, part, changes)).await
        })
        .await
    }

    /// Hear what an open page of theirs should know.
    pub async fn follow(self) -> laravel::Result<Following> {
        let events = laravel::resolve::<Feed>().await?.subscribe();
        let space_id = Nano::find_or_fail(self.page.nano_id).await?.space_id;

        Ok(Following {
            guest: self.guest,
            space_id,
            events,
            // At once, in case they were removed just before this listened...
            look_at: Instant::now(),
        })
    }
}

/// What one open page of a guest hears: only that its own artifact changed, and never what else goes on.
pub struct Following {
    guest: PageGuest,
    space_id: u64,
    events: Receiver<Envelope>,
    look_at: Instant,
}

impl Following {
    /// The next event, or nothing once they may not be here any more.
    pub async fn next(&mut self) -> laravel::Result<Option<FeedEvent>> {
        loop {
            let now = Instant::now();
            let event = match timeout_at(self.look_at, self.events.recv()).await {
                Ok(Ok(envelope)) if !self.is_about(&envelope) => continue,
                // Whoever it's about, this only looks at its own guest. And the space may be gone...
                Ok(Ok(Envelope {
                    event: FeedEvent::GuestsChanged { .. } | FeedEvent::SharedChanged,
                    ..
                }))
                | Err(_) => None,
                // This says nothing but to ask again, which looks who's asking. So it costs nothing here,
                // however often something is saved...
                Ok(Ok(Envelope { event, .. })) if now < self.look_at => return Ok(Some(event)),
                Ok(Ok(Envelope { event, .. })) => Some(event),
                Ok(Err(RecvError::Lagged(_))) => Some(FeedEvent::Connected),
                Ok(Err(RecvError::Closed)) => return Ok(None),
            };

            self.look_at = Instant::now() + LOOK_EVERY;

            let Some(Visit { page, guest }) = visit_of(PageGuest::find(self.guest.id).await?).await? else {
                return Ok(None);
            };
            let is_changed = guest.role != self.guest.role;
            self.guest = guest;

            if is_changed {
                return Ok(Some(FeedEvent::GuestsChanged { page_id: page.id }));
            }

            if event.is_some() {
                return Ok(event);
            }
        }
    }

    fn is_about(&self, Envelope { audience, event }: &Envelope) -> bool {
        let is_heard = *audience == Audience::Space(self.space_id) || *audience == Audience::Guest(self.guest.id);

        is_heard
            && match event {
                FeedEvent::PageChanged { page_id }
                | FeedEvent::ArtifactDataChanged { page_id }
                | FeedEvent::GuestsChanged { page_id } => *page_id == self.guest.page_id,
                FeedEvent::SharedChanged => true,
                _ => false,
            }
    }
}

fn oldest() -> Timestamp {
    laravel::now().timestamp() - (REMEMBERED_DAYS * 24).hours()
}

/// Tell the open pages of those who decide, and of the guests themselves.
async fn announce(page_id: u64) -> laravel::Result<()> {
    // It may have been deleted meanwhile...
    if let Some(page) = Page::find(page_id).await?
        && let Some(nano) = Nano::find(page.nano_id).await?
    {
        laravel::resolve::<Feed>().await?.guests_changed(nano.space_id, page_id);
    }

    Ok(())
}
