//! Who is in which space, and so who may see and change what's there.

use laravel::db::{self, FromRow};
use laravel::hash::Password;
use laravel::model::{create, update};
use serde::Serialize;

use crate::actions::audit;
use crate::models::{ApprovalMode, Did, Nano, Person, Role, Space, SpaceInvite, SpaceMember, User};
use crate::services::feed::{Feed, FeedEvent};

/// What someone is in a space, or nothing if it's not theirs to see. Every check of whether someone
/// belongs somewhere ends up here.
pub async fn role(person: impl Into<Person>, space_id: u64) -> laravel::Result<Option<Role>> {
    let person_id = person.into().id();

    db::query!(
        "SELECT space_members.role FROM space_members
        JOIN spaces ON spaces.id = space_members.space_id
        WHERE space_members.user_id = {person_id} AND space_members.space_id = {space_id}
            AND spaces.deleted_at IS NULL"
    )
    .scalar()
    .await
}

/// A space, as one of its members sees it.
#[derive(Clone, Debug, Serialize, FromRow)]
pub struct SpaceCard {
    pub id: u64,
    pub name: String,
    pub role: Role,
}

/// The spaces someone is in, oldest first.
pub async fn of(person: impl Into<Person>) -> laravel::Result<Vec<SpaceCard>> {
    let person_id = person.into().id();

    db::query!(
        "SELECT spaces.id, spaces.name, space_members.role FROM space_members
        JOIN spaces ON spaces.id = space_members.space_id
        WHERE space_members.user_id = {person_id} AND spaces.deleted_at IS NULL
        ORDER BY space_members.id"
    )
    .select_as()
    .await
}

/// A nano to pick, from any of someone's spaces.
#[derive(Serialize)]
pub struct Choice {
    id: u64,
    name: String,
    space_id: u64,
}

/// Wait until someone isn't in a space any more. For what stays open, like the live screen.
pub async fn until_they_leave(person: impl Into<Person>, space_id: u64) -> laravel::Result<()> {
    let person = person.into();
    let mut events = laravel::resolve::<Feed>().await?.follow(person).await?;

    // After following, in case they left just before...
    while role(person, space_id).await?.is_some() {
        loop {
            match events.next().await? {
                Some(FeedEvent::Moved | FeedEvent::Connected) => break,
                Some(_) => {}
                None => return Ok(()),
            }
        }
    }

    Ok(())
}

/// The nanos someone may choose from for something that's only theirs, like a connection.
pub async fn choices(person: impl Into<Person>) -> laravel::Result<Vec<Choice>> {
    Ok(nanos_of(person)
        .await?
        .into_iter()
        .filter(|nano| nano.archived_at.is_none())
        .map(|nano| Choice {
            id: nano.id,
            name: nano.name,
            space_id: nano.space_id,
        })
        .collect())
}

/// All the nanos someone may use, in any of their spaces, oldest first.
pub async fn nanos_of(person: impl Into<Person>) -> laravel::Result<Vec<Nano>> {
    let spaces: Vec<u64> = of(person).await?.into_iter().map(|space| space.id).collect();

    Nano::query()
        .filter(Nano::space_id.is_in(spaces))
        .order_by(Nano::id.asc())
        .get()
        .await
}

/// Whether a space is there, and wasn't deleted.
pub async fn exists(space_id: u64) -> laravel::Result<bool> {
    Space::query()
        .filter(Space::id.eq(space_id))
        .filter(Space::deleted_at.is_null())
        .exists()
        .await
}

/// Everyone in a space.
pub async fn member_ids(space_id: u64) -> laravel::Result<Vec<u64>> {
    SpaceMember::query()
        .filter(SpaceMember::space_id.eq(space_id))
        .pluck(SpaceMember::user_id)
        .await
}

/// Whether more than one person is in a space.
pub async fn is_shared(space_id: u64) -> laravel::Result<bool> {
    let members = SpaceMember::query()
        .filter(SpaceMember::space_id.eq(space_id))
        .count()
        .await?;

    Ok(members > 1)
}

/// Whether anyone but this space's only member may have left something in it, such as a file on a
/// computer, which doesn't say whose it is.
pub async fn has_been_shared(space_id: u64) -> laravel::Result<bool> {
    Ok(is_shared(space_id).await?
        || SpaceInvite::query()
            .filter(SpaceInvite::space_id.eq(space_id))
            .filter(!SpaceInvite::used_at.is_null())
            .exists()
            .await?)
}

/// The space someone is looking at: the one they opened last, or else their first.
pub async fn current(user: &User) -> laravel::Result<SpaceCard> {
    opened_last(user, of(user).await?)
}

/// The same, out of the ones they're in.
pub fn opened_last(user: &User, mut spaces: Vec<SpaceCard>) -> laravel::Result<SpaceCard> {
    let opened = spaces.iter().position(|space| Some(space.id) == user.space_id);

    if spaces.is_empty() {
        return Err(laravel::abort_with(500, "This account has no space."));
    }

    Ok(spaces.swap_remove(opened.unwrap_or_default()))
}

/// Remember which space someone is looking at.
pub async fn open(user: &User, space_id: u64) -> laravel::Result<()> {
    if user.space_id != Some(space_id) {
        update!(User::query().filter(User::id.eq(user.id)) {
            space_id: Some(space_id),
        })
        .await?;
    }

    Ok(())
}

/// What the space is called that someone gets with their account.
pub fn own_name(name: &str) -> String {
    let start: String = name.chars().take(50).collect();

    format!("{start}'s space")
}

/// Make a space with only this person in it.
pub async fn create(name: &str, owner: &User) -> laravel::Result<Space> {
    db::transaction(async |_tx| {
        let space = create!(Space { name: name }).await?;

        create!(SpaceMember {
            space_id: space.id,
            user_id: owner.id,
            role: Role::Owner,
        })
        .await?;

        audit::by(owner, Did::SpaceMade).in_space(space.id).save().await?;

        Ok(space)
    })
    .await
}

/// Someone new.
pub struct NewAccount<'a> {
    pub name: &'a str,
    pub email: &'a str,
    pub password: &'a Password,
}

/// Create an account, and the space that's only that person's. Every account is made here.
pub async fn create_account(account: NewAccount<'_>) -> laravel::Result<User> {
    db::transaction(async |_tx| {
        let user = create!(User {
            name: account.name,
            email: account.email,
            password: account.password,
            // The database still says Ask, which accounts from before this keep...
            approval_mode: ApprovalMode::Auto,
            memberships: [SpaceMember {
                space: Space {
                    name: own_name(account.name)
                },
                role: Role::Owner,
            }],
        })
        .await?;
        audit::by(&user, Did::Registered).save().await?;

        Ok(user)
    })
    .await
}
