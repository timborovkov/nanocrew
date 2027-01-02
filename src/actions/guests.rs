//! People from outside a space who may open one artifact in it, without an account.
//!
//! They come with a link, and from then on their browser has a token of its own for that artifact. This is the
//! only place that says who such a token is for and what they may do. A guest is never a `Person`, so nothing
//! that works for one can be given to them by mistake.

use std::collections::HashSet;
use std::time::Duration;

use laravel::db::{self, FromRow};
use laravel::model::{create, update};
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{Instant, timeout_at};

use crate::actions::artifact_data::{self, Change, Part, Refused};
use crate::actions::delegation::Aftermath;
use crate::actions::devices::Login;
use crate::actions::invites::hash;
use crate::actions::{audit, guest_chats, page_links, pages, spaces};
use crate::ai::ChosenModel;
use crate::models::{
    About, ArtifactComment, Did, GuestLink, GuestRole, Nano, Page, PageGuest, PagePicture, PageRevision, Person, User,
};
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

/// Whose word something is, and who pays for what comes of it.
#[derive(Clone, Copy, Debug)]
struct Decider {
    /// Nobody, if whoever invited a guest who decides has left.
    payer: Option<u64>,
    /// The guest, if it's one.
    guest: Option<u64>,
}

impl Decider {
    fn member(by: Person) -> Self {
        Self {
            payer: Some(by.id()),
            guest: None,
        }
    }
}

/// Make a link, and give back its id and token. Nothing if there are too many already.
pub async fn invite(
    page: &Page,
    login: &Login,
    by: impl Into<Person>,
    terms: Terms,
) -> laravel::Result<Option<(u64, String)>> {
    let by = Decider::member(by.into());
    let made = login.transaction(async || add_link(page.id, by, terms).await).await?;

    announce(page.id).await?;

    Ok(match made {
        Invited::Link(id, token) => Some((id, token)),
        Invited::Full | Invited::NobodyPays => None,
    })
}

/// What came of asking for a link.
pub enum Invited {
    /// Its id and token.
    Link(u64, String),
    /// There are too many already.
    Full,
    /// It was a guest who asked, and whoever invited them left.
    NobodyPays,
}

/// Call it in a transaction that knows that they may.
async fn add_link(page_id: u64, by: Decider, terms: Terms) -> laravel::Result<Invited> {
    // Whoever has such a link would decide about everyone else, whoever they turn out to be...
    laravel::abort_unless(!terms.role.may_manage(), 422)?;

    let Some(payer) = by.payer else {
        return Ok(Invited::NobodyPays);
    };
    let (now, token) = (laravel::now().timestamp(), laravel::str::random(TOKEN_CHARS));
    forget_ended_links(Some(page_id)).await?;

    let open = GuestLink::query()
        .filter(GuestLink::page_id.eq(page_id))
        .count()
        .await?;

    if open >= MAX_LINKS {
        return Ok(Invited::Full);
    }

    // What it said, and what was said about it, while nobody from outside could open it stays in the space...
    if !is_open(page_id).await? {
        let latest = ArtifactComment::query()
            .filter(ArtifactComment::page_id.eq(page_id))
            .order_by(ArtifactComment::id.desc())
            .first()
            .await?;

        Page::query()
            .filter(Page::id.eq(page_id))
            .update()
            .guests_since(Some(Page::find_or_fail(page_id).await?.revision))
            .comments_since(Some(latest.map_or(0, |comment| comment.id)))
            .await?;
    }

    let link = create!(GuestLink {
        page_id: page_id,
        invited_by: payer,
        guest_id: by.guest,
        role: terms.role,
        token_hash: hash(&token),
        expires_at: terms.days.map(|days| now + (i64::from(days) * 24).hours()),
        most_uses: terms.most_uses,
    })
    .await?;

    Ok(Invited::Link(link.id, token))
}

/// Whether someone from outside has it or could join it.
pub async fn is_open(page_id: u64) -> laravel::Result<bool> {
    let has_guests = PageGuest::query()
        .filter(PageGuest::page_id.eq(page_id))
        .exists()
        .await?;

    Ok(has_guests
        || GuestLink::query()
            .filter(GuestLink::page_id.eq(page_id))
            .exists()
            .await?)
}

/// Those of a space that someone from outside has or could join.
pub async fn open_in(space_id: u64) -> laravel::Result<HashSet<u64>> {
    let open: Vec<(u64,)> = db::query!(
        "SELECT pages.id FROM pages JOIN nanos ON nanos.id = pages.nano_id
        WHERE nanos.space_id = {space_id} AND (
            EXISTS (SELECT 1 FROM page_guests WHERE page_guests.page_id = pages.id)
            OR EXISTS (SELECT 1 FROM guest_links WHERE guest_links.page_id = pages.id)
        )"
    )
    .select_as()
    .await?;

    Ok(open.into_iter().map(|(id,)| id).collect())
}

/// The link stops working at once. Whoever joined with it stays.
pub async fn end_link(link: GuestLink) -> laravel::Result<()> {
    let page_id = link.page_id;
    link.delete().await?;

    announce(page_id).await
}

/// What someone may do from now on, also where they have it open already. If that's less, the link they came by
/// ends too, or they could join with it again as what they were.
///
/// Whoever lets a guest write to the nano pays for that, also if someone else invited them to only look. The same
/// goes for whoever lets them invite others.
pub async fn change_role(
    guest: &PageGuest,
    login: &Login,
    by: impl Into<Person>,
    role: GuestRole,
) -> laravel::Result<()> {
    let by = Decider::member(by.into());
    let aftermath = login.transaction(async || give_role(guest.id, by, role).await).await?;
    aftermath.carry_out().await?;

    announce(guest.page_id).await
}

/// Call it in a transaction that knows that they may.
async fn give_role(guest_id: u64, by: Decider, role: GuestRole) -> laravel::Result<Aftermath> {
    let before = PageGuest::find(guest_id).await?.ok_or_else(|| laravel::abort(404))?;
    update!(PageGuest::query().filter(PageGuest::id.eq(guest_id)) { role }).await?;

    if let Some(link) = link_of(&before).await?
        && link.role > role
    {
        link.delete().await?;
    }

    // Who came by those stays, as with anyone else's...
    if before.role.may_manage() && !role.may_manage() {
        GuestLink::query()
            .filter(GuestLink::guest_id.eq(guest_id))
            .delete()
            .await?;
    }

    let costs_more = role.may_write() && !before.role.may_write() || role.may_manage() && !before.role.may_manage();

    if costs_more && before.invited_by != by.payer {
        laravel::abort_unless(by.payer.is_some(), 403)?;
        PageGuest::query()
            .filter(PageGuest::id.eq(guest_id))
            .update()
            .invited_by(by.payer)
            .await?;

        return guest_chats::start_over(vec![guest_id]).await;
    }

    // What the nano is doing for them was asked for by someone who could do more...
    if role < before.role {
        return guest_chats::end(vec![guest_id]).await;
    }

    Ok(Aftermath::default())
}

/// They're out at once, and what was only theirs is gone. What they changed for everyone stays. The link they came
/// by ends too, or they could come back with it, and so do those they made.
pub async fn remove(guest: &PageGuest) -> laravel::Result<()> {
    db::transaction(async |_tx| take_out(guest).await)
        .await?
        .carry_out()
        .await?;

    announce(guest.page_id).await
}

async fn take_out(guest: &PageGuest) -> laravel::Result<Aftermath> {
    if let Some(link) = link_of(guest).await? {
        link.delete().await?;
    }

    forget(guest).await
}

/// They go by themselves, which ends nothing for the others.
pub async fn leave(guest: &PageGuest) -> laravel::Result<()> {
    db::transaction(async |_tx| forget(guest).await)
        .await?
        .carry_out()
        .await?;

    audit::by_guest(guest, Did::GuestLeft)
        .about_page(&Page::find_or_fail(guest.page_id).await?)
        .await?
        .save()
        .await?;

    announce(guest.page_id).await
}

/// End what the nano does for them, and delete them with what they said to each other.
async fn forget(guest: &PageGuest) -> laravel::Result<Aftermath> {
    let aftermath = guest_chats::end(vec![guest.id]).await?;
    PageGuest::query().filter(PageGuest::id.eq(guest.id)).delete().await?;
    guest_chats::sweep().await?;

    Ok(aftermath)
}

/// The artifact is about to be deleted, in the same transaction, and its guests with it.
pub async fn page_goes(page_id: u64) -> laravel::Result<Aftermath> {
    guest_chats::end(of(page_id).await?).await
}

/// The ids of everyone who joined an artifact.
async fn of(page_id: u64) -> laravel::Result<Vec<u64>> {
    PageGuest::query()
        .filter(PageGuest::page_id.eq(page_id))
        .pluck(PageGuest::id)
        .await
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

/// Someone left the space, in the same transaction. Their links end, and their guests stay. Those can't write to a
/// nano until someone else pays for it, and what they wrote before is gone, because only the two of them read it.
pub async fn inviter_leaves(person: Person, space_id: u64) -> laravel::Result<Aftermath> {
    let id = person.id();

    db::query!(
        "DELETE FROM guest_links WHERE invited_by = {id} AND page_id IN (
            SELECT pages.id FROM pages JOIN nanos ON nanos.id = pages.nano_id WHERE nanos.space_id = {space_id}
        )"
    )
    .delete()
    .await?;
    let theirs = PageGuest::query()
        .filter(PageGuest::invited_by.eq(id))
        .filter(db::raw!(
            "page_id IN (
                SELECT pages.id FROM pages JOIN nanos ON nanos.id = pages.nano_id WHERE nanos.space_id = {space_id}
            )"
        ))
        .pluck(PageGuest::id)
        .await?;
    PageGuest::query()
        .filter(PageGuest::id.is_in(theirs.clone()))
        .update()
        .invited_by(None::<u64>)
        .await?;

    guest_chats::start_over(theirs).await
}

/// Forget links that ended, and guests whose browsers forgot them too.
pub async fn forget_old() -> laravel::Result<()> {
    forget_ended_links(None).await?;
    PageGuest::query()
        .filter(PageGuest::last_seen_at.le(oldest()))
        .delete()
        .await?;

    guest_chats::sweep().await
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
    /// How often each guest may write to the nano in a day.
    messages_a_day: u32,
    /// What they should know before guests write at their cost.
    costs: Costs,
}

/// What it means for whoever is looking when guests they invited write to the nano.
#[derive(Serialize)]
struct Costs {
    /// Whether nothing stops what it can cost in a month.
    has_no_limit: bool,
    /// Whether the nano can answer guests with the model it uses for them.
    can_answer: bool,
}

#[derive(Serialize, FromRow)]
struct GuestCard {
    id: u64,
    name: String,
    role: GuestRole,
    last_seen_at: Timestamp,
    /// What they came by, if it's still there.
    link_id: Option<u64>,
    /// The guest who let them in, if one did and is still there.
    let_in_by: Option<String>,
    /// Who pays for what they write to the nano, and reads it.
    payer_id: Option<u64>,
    payer: Option<String>,
    /// Whether they wrote to it.
    has_written: bool,
    /// Another one whenever there's more to read, so an open page knows to read it again. Only for whoever pays.
    latest: Option<String>,
}

/// A link that still works. It can't be shown again.
#[derive(Serialize, FromRow)]
struct LinkCard {
    id: u64,
    inviter: String,
    /// Whether a guest made it.
    by_guest: bool,
    role: GuestRole,
    created_at: Timestamp,
    expires_at: Option<Timestamp>,
    most_uses: Option<u32>,
    uses: u32,
}

pub async fn shared(page: &Page, viewer: &User) -> laravel::Result<Shared> {
    let (page_id, oldest) = (page.id, oldest());
    let viewer_id = viewer.id;
    let nano = Nano::find_or_fail(page.nano_id).await?;

    Ok(Shared {
        guests: db::query!(
            "SELECT page_guests.id, page_guests.name, role, last_seen_at, link_id, invited_by AS payer_id,
                (SELECT name FROM page_guests AS others WHERE others.id = page_guests.let_in_by) AS let_in_by,
                users.name AS payer, page_guests.conversation_id IS NOT NULL AS has_written,
                CASE WHEN invited_by = {viewer_id} THEN (
                    SELECT runs.id || ' ' || status || ' ' || COALESCE((
                        SELECT MAX(id) FROM agent_conversation_messages
                        WHERE conversation_id = page_guests.conversation_id
                    ), 0)
                    FROM runs WHERE guest_id = page_guests.id ORDER BY runs.id DESC LIMIT 1
                ) END AS latest
            FROM page_guests LEFT JOIN users ON users.id = invited_by
            WHERE page_id = {page_id} AND last_seen_at > {oldest} ORDER BY page_guests.id"
        )
        .select_as()
        .await?,
        links: links(page_id).await?,
        messages_a_day: page.guest_messages_a_day,
        costs: Costs {
            has_no_limit: viewer.spending_limit.is_none(),
            can_answer: ChosenModel::may_serve_guests(&nano, viewer).await?,
        },
    })
}

/// Those that still work, the newest first.
async fn links(page_id: u64) -> laravel::Result<Vec<LinkCard>> {
    let now = laravel::now().timestamp();

    db::query!(
        "SELECT guest_links.id, COALESCE(page_guests.name, users.name) AS inviter, guest_id IS NOT NULL AS by_guest,
            guest_links.role, guest_links.created_at, expires_at, most_uses, uses
        FROM guest_links JOIN users ON users.id = guest_links.invited_by
        LEFT JOIN page_guests ON page_guests.id = guest_id
        WHERE guest_links.page_id = {page_id} AND (expires_at IS NULL OR expires_at > {now})
            AND (most_uses IS NULL OR uses < most_uses)
        ORDER BY guest_links.id DESC"
    )
    .select_as()
    .await
}

/// What a guest who decides about the others sees of them. Nothing says what the others wrote, or whether they did.
#[derive(Serialize)]
pub struct Managed {
    guests: Vec<Companion>,
    links: Vec<LinkCard>,
    /// Who pays for those they invite. Without one, they can't.
    payer: Option<String>,
}

#[derive(Serialize, FromRow)]
struct Companion {
    id: u64,
    name: String,
    role: GuestRole,
    last_seen_at: Timestamp,
    link_id: Option<u64>,
    is_me: bool,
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
    /// The guest who sent it for them, if one did.
    guest: Option<String>,
    role: GuestRole,
}

/// What a link offers, if it still works and is for this artifact.
pub async fn offer(page_id: u64, token_hash: &str) -> laravel::Result<Option<Offer>> {
    let now = laravel::now().timestamp();

    let offers: Vec<Offer> = db::query!(
        "SELECT pages.title, users.name AS inviter, guest_links.role,
            (SELECT name FROM page_guests WHERE page_guests.id = guest_links.guest_id) AS guest
        FROM guest_links
        JOIN pages ON pages.id = guest_links.page_id
        JOIN nanos ON nanos.id = pages.nano_id
        JOIN spaces ON spaces.id = nanos.space_id
        JOIN users ON users.id = guest_links.invited_by
        JOIN space_members ON space_members.space_id = spaces.id AND space_members.user_id = users.id
        WHERE token_hash = {token_hash} AND guest_links.page_id = {page_id} AND spaces.deleted_at IS NULL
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
        let guest = create!(PageGuest {
            page_id,
            link_id: link.id,
            let_in_by: link.guest_id,
            invited_by: Some(link.invited_by),
            name,
            role: link.role,
            token_hash: hash(&token),
            last_seen_at: now,
        })
        .await?;

        audit::by_guest(&guest, Did::GuestJoined)
            .about_page(&Page::find_or_fail(page_id).await?)
            .await?
            .save()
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

    /// One of the versions they may go back to, or nothing if it's older than that or they may not.
    pub async fn version(&self, number: u32) -> laravel::Result<Option<PageRevision>> {
        if !self.may_open(number) {
            return Ok(None);
        }

        let mut revision = pages::revision(&self.page, number).await?;
        revision.iter_mut().for_each(page_links::hide_lists);

        Ok(revision)
    }

    /// Those versions, the newest first. Only whoever may go back gets to know that there are any.
    pub async fn versions(&self) -> laravel::Result<Vec<pages::Version>> {
        let mut versions = match self.guest.role.may_edit() {
            true => pages::versions(&self.page).await?,
            false => Vec::new(),
        };
        versions.retain(|version| self.may_open(version.number));

        Ok(versions)
    }

    pub fn may_open(&self, number: u32) -> bool {
        // Without it, nobody knows what was there before...
        let since = self.page.guests_since.unwrap_or(self.page.revision);

        self.guest.role.may_edit() && number >= since
    }

    /// A picture that's in what they see, or in a version they may go back to. Older ones had others.
    pub async fn picture(&self, key: &str) -> laravel::Result<PagePicture> {
        for version in self.versions().await? {
            if let Some(revision) = self.version(version.number).await?
                && let Ok(picture) = page_links::find_picture(&revision, key).await
            {
                return Ok(picture);
            }
        }

        page_links::find_picture(&self.shown().await?, key).await
    }

    /// Bring back an older version, as the newest one.
    pub async fn restore(&self, number: u32) -> laravel::Result<()> {
        self.edit(async |visit| {
            laravel::abort_unless(visit.may_open(number), 404)?;

            pages::restore(&visit.page, number).await
        })
        .await
    }

    /// Save the cells they changed in a spreadsheet.
    pub async fn change_cells(&self, seen: u32, source: String) -> laravel::Result<()> {
        self.edit(async |visit| pages::change_cells(&visit.page, seen, source, true).await)
            .await
    }

    /// Change the artifact, if they still may.
    pub async fn edit<T>(&self, change: impl AsyncFnOnce(Self) -> laravel::Result<T>) -> laravel::Result<T> {
        self.while_may(GuestRole::may_edit, change).await
    }

    /// Say something about it, if they still may.
    pub async fn comment<T>(&self, say: impl AsyncFnOnce(Self) -> laravel::Result<T>) -> laravel::Result<T> {
        self.while_may(GuestRole::may_comment, say).await
    }

    /// Do something in the transaction that looks at who they are now. They may have been removed meanwhile, or get
    /// to do less.
    async fn while_may<T>(
        &self,
        may: fn(GuestRole) -> bool,
        then: impl AsyncFnOnce(Self) -> laravel::Result<T>,
    ) -> laravel::Result<T> {
        db::transaction(async |_tx| {
            let visit = visit_of(PageGuest::find(self.guest.id).await?)
                .await?
                .ok_or_else(|| laravel::abort(404))?;

            laravel::abort_unless(may(visit.guest.role), 403)?;

            Box::pin(then(visit)).await
        })
        .await
    }

    /// The others and the links, for a guest who decides about them.
    pub async fn managed(&self) -> laravel::Result<Option<Managed>> {
        if !self.guest.role.may_manage() {
            return Ok(None);
        }

        let (page_id, me, oldest) = (self.page.id, self.guest.id, oldest());

        Ok(Some(Managed {
            guests: db::query!(
                "SELECT id, name, role, last_seen_at, link_id, id = {me} AS is_me FROM page_guests
                WHERE page_id = {page_id} AND last_seen_at > {oldest} ORDER BY id"
            )
            .select_as()
            .await?,
            links: links(page_id).await?,
            payer: match self.guest.invited_by {
                Some(id) => User::find(id).await?.map(|user| user.name),
                None => None,
            },
        }))
    }

    /// Make a link for others, at the cost of whoever pays for this guest.
    pub async fn invite(&self, terms: Terms) -> laravel::Result<Invited> {
        let made = self
            .while_may(GuestRole::may_manage, async |visit| {
                let made = add_link(visit.page.id, visit.decider(), terms).await?;

                if matches!(made, Invited::Link(..)) {
                    visit
                        .did(Did::GuestLinkMade)
                        .await?
                        .detail(audit::guest_role(terms.role))
                        .save()
                        .await?;
                }

                Ok(made)
            })
            .await?;

        announce(self.page.id).await?;

        Ok(made)
    }

    pub async fn end_link(&self, id: u64) -> laravel::Result<()> {
        self.while_may(GuestRole::may_manage, async |visit| {
            let link = GuestLink::find(id).await?.filter(|link| link.page_id == visit.page.id);

            link.ok_or_else(|| laravel::abort(404))?.delete().await?;

            visit.did(Did::GuestLinkEnded).await?.save().await
        })
        .await?;

        announce(self.page.id).await
    }

    /// Say what another guest may do, which is never to decide about others.
    pub async fn change_role(&self, guest_id: u64, role: GuestRole) -> laravel::Result<()> {
        laravel::abort_unless(!role.may_manage(), 403)?;

        let aftermath = self
            .while_may(GuestRole::may_manage, async |visit| {
                let guest = visit.other(guest_id).await?;

                let aftermath = give_role(guest.id, visit.decider(), role).await?;
                visit
                    .did(Did::GuestRoleChanged)
                    .await?
                    .about(About::Guest, guest.id)
                    .detail(audit::guest_role(role))
                    .save()
                    .await?;

                Ok(aftermath)
            })
            .await?;
        aftermath.carry_out().await?;

        announce(self.page.id).await
    }

    pub async fn remove(&self, guest_id: u64) -> laravel::Result<()> {
        let aftermath = self
            .while_may(GuestRole::may_manage, async |visit| {
                let guest = visit.other(guest_id).await?;
                visit
                    .did(Did::GuestRemoved)
                    .await?
                    .about(About::Guest, guest.id)
                    .save()
                    .await?;

                take_out(&guest).await
            })
            .await?;
        aftermath.carry_out().await?;

        announce(self.page.id).await
    }

    /// Delete the artifact, for everyone.
    pub async fn delete(&self) -> laravel::Result<()> {
        let (page, aftermath) = self
            .while_may(GuestRole::may_manage, async |visit| {
                visit.did(Did::ArtifactDeleted).await?.save().await?;
                let page = visit.page.clone();

                Ok((visit.page, pages::record_delete(page).await?))
            })
            .await?;

        pages::end_deleted(&page, aftermath).await
    }

    /// What this guest did, for the log of the space that the artifact is in.
    async fn did(&self, did: Did) -> laravel::Result<audit::Record> {
        audit::by_guest(&self.guest, did).about_page(&self.page).await
    }

    fn decider(&self) -> Decider {
        Decider {
            payer: self.guest.invited_by,
            guest: Some(self.guest.id),
        }
    }

    /// Someone this guest may decide about. Only people in the space decide about those who can do so themselves.
    async fn other(&self, guest_id: u64) -> laravel::Result<PageGuest> {
        let guest = PageGuest::find(guest_id)
            .await?
            .filter(|guest| guest.page_id == self.page.id)
            .ok_or_else(|| laravel::abort(404))?;
        laravel::abort_unless(!guest.role.may_manage(), 403)?;

        Ok(guest)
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
            a_day: self.page.guest_messages_a_day,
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
    /// How often they may write to the nano in a day.
    a_day: u32,
    events: Receiver<Envelope>,
    look_at: Instant,
}

impl Following {
    /// The next event, or nothing once they may not be here any more.
    pub async fn next(&mut self) -> laravel::Result<Option<FeedEvent>> {
        loop {
            let now = Instant::now();
            let heard = timeout_at(self.look_at, self.events.recv()).await;
            let is_about_guests = matches!(
                &heard,
                Ok(Ok(envelope)) if matches!(envelope.event, FeedEvent::GuestsChanged { .. }) && self.is_about(envelope)
            );
            let event = match heard {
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
            // Who pays for them, or how often they may write...
            let has_other_chat = guest.role.may_write()
                && (guest.invited_by, page.guest_messages_a_day) != (self.guest.invited_by, self.a_day);
            self.guest = guest;
            self.a_day = page.guest_messages_a_day;

            // And whoever decides about the others sees them...
            if is_changed || is_about_guests && self.guest.role.may_manage() {
                return Ok(Some(FeedEvent::GuestsChanged { page_id: page.id }));
            }

            if event.is_some() {
                return Ok(event);
            }

            if has_other_chat {
                return Ok(Some(FeedEvent::GuestChatChanged { page_id: page.id }));
            }
        }
    }

    fn is_about(&self, Envelope { audience, event }: &Envelope) -> bool {
        let is_heard = *audience == Audience::Space(self.space_id) || *audience == Audience::Guest(self.guest.id);

        is_heard
            && match event {
                FeedEvent::PageChanged { page_id }
                | FeedEvent::ArtifactDataChanged { page_id }
                | FeedEvent::CommentsChanged { page_id }
                | FeedEvent::GuestChatChanged { page_id }
                | FeedEvent::GuestsChanged { page_id } => *page_id == self.guest.page_id,
                FeedEvent::SharedChanged => true,
                _ => false,
            }
    }
}

fn oldest() -> Timestamp {
    laravel::now().timestamp() - (REMEMBERED_DAYS * 24).hours()
}

/// A guest and whoever pays for them should look again at what they said to the nano.
pub async fn announce_chat(guest: &PageGuest) -> laravel::Result<()> {
    let payer = match guest.invited_by {
        Some(id) => User::find(id).await?,
        None => None,
    };

    if let Some(payer) = payer {
        laravel::resolve::<Feed>()
            .await?
            .guest_chat_changed(guest.id, guest.page_id, (&payer).into());
    }

    Ok(())
}

/// The guest with this id, as someone who may be here.
pub async fn find(guest_id: u64) -> laravel::Result<Option<Visit>> {
    visit_of(PageGuest::find(guest_id).await?).await
}

/// Tell the open pages of those who decide, and of the guests themselves.
pub(super) async fn announce(page_id: u64) -> laravel::Result<()> {
    // It may have been deleted meanwhile...
    if let Some(page) = Page::find(page_id).await?
        && let Some(nano) = Nano::find(page.nano_id).await?
    {
        laravel::resolve::<Feed>().await?.guests_changed(nano.space_id, page_id);
    }

    Ok(())
}
