//! Links that let someone into a space, once.

use laravel::db::{self, FromRow};
use laravel::mail;
use laravel::model::create;
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::actions::devices::Login;
use crate::actions::{members, spaces};
use crate::mail::Invitation;
use crate::models::{Person, Space, SpaceInvite, User};
use crate::services::feed::Feed;

/// How many links of one space can be waiting for someone.
pub const MAX_OPEN: u64 = 20;

const DAYS: i64 = 7;
const TOKEN_CHARS: usize = 43;

/// A link that nobody used yet, for the owners. It can't be shown again.
#[derive(Serialize, FromRow)]
pub struct Card {
    id: u64,
    inviter: String,
    email: Option<String>,
    created_at: Timestamp,
    expires_at: Timestamp,
}

pub async fn open_ones(space_id: u64) -> laravel::Result<Vec<Card>> {
    let now = laravel::now().timestamp();

    db::query!(
        "SELECT space_invites.id, users.name AS inviter, space_invites.email, space_invites.created_at, expires_at
        FROM space_invites JOIN users ON users.id = invited_by
        WHERE space_invites.space_id = {space_id} AND used_at IS NULL AND expires_at > {now}
        ORDER BY space_invites.id DESC"
    )
    .select_as()
    .await
}

/// Make a link, and give back its ID and token. Nothing if there are too many already.
pub async fn invite(
    space: &Space,
    login: &Login,
    by: impl Into<Person>,
    email: Option<String>,
) -> laravel::Result<Option<(u64, String)>> {
    let (by, now) = (by.into(), laravel::now().timestamp());
    let token = laravel::str::random(TOKEN_CHARS);

    let saved = login
        .transaction(async || {
            SpaceInvite::query()
                .filter(SpaceInvite::space_id.eq(space.id))
                .filter(SpaceInvite::used_at.is_null())
                .filter(SpaceInvite::expires_at.le(now))
                .delete()
                .await?;

            let open = SpaceInvite::query()
                .filter(SpaceInvite::space_id.eq(space.id))
                .filter(SpaceInvite::used_at.is_null())
                .count()
                .await?;

            if open >= MAX_OPEN {
                return Ok(None);
            }

            let invite = create!(SpaceInvite {
                space_id: space.id,
                invited_by: by.id(),
                token_hash: hash(&token),
                email: email,
                expires_at: now + (DAYS * 24).hours(),
            })
            .await?;

            Ok(Some(invite.id))
        })
        .await?;

    laravel::resolve::<Feed>().await?.space_changed(space.id);

    Ok(saved.map(|id| (id, token)))
}

/// Send someone their link. Gives back whether that worked, because it can still be passed on by hand.
pub async fn send(space: &Space, by: &User, email: &str, link: String) -> bool {
    let invitation = Invitation {
        inviter: by.name.clone(),
        space: space.name.clone(),
        link,
        days: DAYS,
    };

    match mail::to(email).send(invitation).await {
        Ok(_) => true,
        Err(_) => {
            // Its own words can repeat what was sent, and the link is a secret...
            tracing::warn!("couldn't send an invite by email");
            false
        }
    }
}

/// Whether email goes anywhere. Until someone sets it up it's written to the log, links and all.
pub fn can_send() -> bool {
    laravel::config().mail.default != "log"
}

pub async fn cancel(invite: SpaceInvite) -> laravel::Result<()> {
    let space_id = invite.space_id;

    // One that someone just used is part of what happened...
    SpaceInvite::query()
        .filter(SpaceInvite::id.eq(invite.id))
        .filter(SpaceInvite::used_at.is_null())
        .delete()
        .await?;
    laravel::resolve::<Feed>().await?.space_changed(space_id);

    Ok(())
}

/// What someone sees before they join.
#[derive(Serialize, FromRow)]
pub struct Offer {
    space: String,
    inviter: String,
    expires_at: Timestamp,
}

/// What a link offers, if it still works.
pub async fn offer(token_hash: &str) -> laravel::Result<Option<Offer>> {
    let now = laravel::now().timestamp();

    let offers: Vec<Offer> = db::query!(
        "SELECT spaces.name AS space, users.name AS inviter, space_invites.expires_at FROM space_invites
        JOIN spaces ON spaces.id = space_invites.space_id
        JOIN users ON users.id = space_invites.invited_by
        JOIN space_members ON space_members.space_id = spaces.id AND space_members.user_id = users.id
        WHERE token_hash = {token_hash} AND used_at IS NULL AND expires_at > {now}
            AND spaces.deleted_at IS NULL AND space_members.role = 'owner'"
    )
    .select_as()
    .await?;

    Ok(offers.into_iter().next())
}

/// The space a link is for, if this person is in it already.
pub async fn space_of(token_hash: &str, person: impl Into<Person>) -> laravel::Result<Option<u64>> {
    let invite = SpaceInvite::query()
        .filter(SpaceInvite::token_hash.eq(token_hash))
        .first()
        .await?;

    match invite {
        Some(invite) if spaces::role(person, invite.space_id).await?.is_some() => Ok(Some(invite.space_id)),
        _ => Ok(None),
    }
}

/// Use a link up. Gives back its space, or nothing if it doesn't work any more.
///
/// It's one update, so two people who come at the same time can't both have it. Call it in the
/// transaction that lets the person in, so if that fails the link still works.
pub async fn claim(token_hash: &str) -> laravel::Result<Option<u64>> {
    let now = laravel::now().timestamp();
    let claimed = db::query!(
        "UPDATE space_invites SET used_at = {now}, updated_at = {now}
        WHERE token_hash = {token_hash} AND used_at IS NULL AND expires_at > {now}
            AND EXISTS (
                SELECT 1 FROM space_members JOIN spaces ON spaces.id = space_members.space_id
                WHERE space_members.space_id = space_invites.space_id
                    AND space_members.user_id = space_invites.invited_by
                    AND space_members.role = 'owner' AND spaces.deleted_at IS NULL
            )"
    )
    .update()
    .await?;

    if claimed == 0 {
        return Ok(None);
    }

    let invite = SpaceInvite::query()
        .filter(SpaceInvite::token_hash.eq(token_hash))
        .first_or_fail()
        .await?;

    Ok(Some(invite.space_id))
}

/// Let someone with an account in. Gives back the space, or nothing if the link doesn't work.
pub async fn join(token_hash: &str, user: &User) -> laravel::Result<Option<u64>> {
    // Twice from two tabs, or a link for a space they're in, uses nothing up...
    if let Some(space_id) = space_of(token_hash, user).await? {
        return Ok(Some(space_id));
    }

    let joined = db::transaction(async |_tx| {
        let Some(space_id) = claim(token_hash).await? else {
            return Ok(None);
        };

        members::add(user, space_id).await?;

        Ok(Some(space_id))
    })
    .await?;

    if let Some(space_id) = joined {
        members::announce(user, space_id).await?;
    }

    Ok(joined)
}

/// The SHA-256 of a token or anything else, in hex.
pub fn hash(of: impl AsRef<[u8]>) -> String {
    Sha256::digest(of).iter().map(|byte| format!("{byte:02x}")).collect()
}
