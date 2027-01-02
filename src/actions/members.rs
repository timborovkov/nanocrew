//! Who comes and goes in a space, and what happens to what they had there.

use laravel::container::Inject;
use laravel::db;
use laravel::model::{create, update};
use laravel::task;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::delegation::{self, Aftermath};
use crate::actions::devices::Login;
use crate::actions::{
    artifact_data, artifact_problems, audit, chat_apps, chat_reads, guests, mail, message_queue, nanos, own_computers,
    pins, push, routines, runs, spaces, tailnets, tasks, telegram, uploads,
};
use crate::models::{
    About, Did, Group, List, Memory, Nano, NanoChoice, Person, Role, Routine, Space, SpaceInvite, SpaceMember, User,
};
use crate::services::feed::Feed;
use crate::services::runner::Runner;
use crate::services::sandbox::Sandbox;

/// Someone in a space, as the others see them.
#[derive(Serialize)]
pub struct Card {
    id: u64,
    name: String,
    /// Tells two people with the same name apart, for whoever decides who's in the space.
    email: Option<String>,
    role: Role,
    is_you: bool,
    joined_at: Timestamp,
}

/// Everyone in a space, the longest there first.
pub async fn cards(space_id: u64, viewer: impl Into<Person>) -> laravel::Result<Vec<Card>> {
    let viewer = viewer.into();
    let members = of(space_id).await?;
    let is_owner = members
        .iter()
        .any(|member| member.user_id == viewer.id() && member.role == Role::Owner);
    let mut cards = Vec::with_capacity(members.len());

    for member in members {
        let user = User::find_or_fail(member.user_id).await?;

        cards.push(Card {
            id: member.id,
            name: user.name,
            email: is_owner.then_some(user.email),
            role: member.role,
            is_you: member.user_id == viewer.id(),
            joined_at: member.created_at,
        });
    }

    Ok(cards)
}

async fn of(space_id: u64) -> laravel::Result<Vec<SpaceMember>> {
    SpaceMember::query()
        .filter(SpaceMember::space_id.eq(space_id))
        .order_by(SpaceMember::id.asc())
        .get()
        .await
}

/// Put someone in a space and show it to them. Only for someone whose invite was just claimed, in the
/// same transaction.
pub async fn add(user: &User, space_id: u64) -> laravel::Result<()> {
    create!(SpaceMember {
        space_id: space_id,
        user_id: user.id,
        role: Role::Member,
    })
    .await?;

    audit::by(user, Did::Joined).in_space(space_id).save().await?;

    spaces::open(user, space_id).await
}

/// Tell the open pages of everyone there, and of whoever joined.
pub async fn announce(user: &User, space_id: u64) -> laravel::Result<()> {
    let person = Person::from(user);

    db::after_commit(async move || {
        let feed = laravel::resolve::<Feed>().await?;
        feed.moved(person);
        feed.space_changed(space_id);

        Ok(())
    })
    .await
}

/// Let someone else decide too.
pub async fn make_owner(member: &SpaceMember, login: &Login) -> laravel::Result<()> {
    login
        .transaction(async || {
            SpaceMember::query()
                .filter(SpaceMember::id.eq(member.id))
                .update()
                .role(Role::Owner)
                .await
        })
        .await?;

    laravel::resolve::<Feed>().await?.space_changed(member.space_id);

    Ok(())
}

/// Take someone out of a space, because they leave or an owner removes them. Gives back `false` if
/// nobody would be left to decide.
///
/// What they made stays, and so do their messages. Their work ends, their routines pass to an owner,
/// and what was only theirs, such as which model they chose for a nano, is forgotten.
pub async fn remove(member: &SpaceMember, by: impl Into<Person>) -> laravel::Result<bool> {
    let (person, by, space_id) = (Person::from(member), by.into(), member.space_id);

    let ended = db::transaction(async |_tx| {
        let members = of(space_id).await?;
        let mut owners: Vec<_> = members
            .iter()
            .filter(|other| other.role == Role::Owner && other.user_id != person.id())
            .map(Person::from)
            .collect();

        // The one who removes them comes first, and otherwise the one who's been there longest...
        owners.sort_by_key(|owner| *owner != by);

        let Some(heir) = owners.first().copied() else {
            return Ok(None);
        };

        // First, so nothing new can start for them...
        SpaceMember::query()
            .filter(SpaceMember::id.eq(member.id))
            .delete()
            .await?;

        let nanos = nanos_in(space_id).await?;
        let mut aftermath = Aftermath::default();

        for nano in &nanos {
            aftermath.add(delegation::end_all(nano, Some(person)).await?);

            for routine in routines::of(nano.id).await? {
                if Person::from(&routine) == person {
                    routines::inherit(routine, heir).await?;
                }
            }
        }

        // Who wrote what stays as it was, because that decides how far a nano may trust it...
        update!(Nano::query().filter(Nano::space_id.eq(space_id)).filter(Nano::creator_id.eq(person.id())) {
            creator_id: heir.id(),
        })
        .await?;
        update!(Group::query().filter(Group::space_id.eq(space_id)).filter(Group::creator_id.eq(person.id())) {
            creator_id: heir.id(),
        })
        .await?;
        update!(List::query().filter(List::space_id.eq(space_id)).filter(List::maker_id.eq(person.id())) {
            maker_id: heir.id(),
        })
        .await?;
        tasks::leave(space_id, person, heir).await?;
        SpaceInvite::query()
            .filter(SpaceInvite::space_id.eq(space_id))
            .filter(SpaceInvite::invited_by.eq(person.id()))
            .filter(SpaceInvite::used_at.is_null())
            .delete()
            .await?;
        message_queue::forget(person, space_id).await?;
        forget_choices(&nanos, person).await?;
        pins::forget(person, space_id).await?;
        chat_reads::forget(person, space_id).await?;
        artifact_data::forget(person, space_id).await?;
        artifact_problems::forget(person, space_id).await?;
        aftermath.add(guests::inviter_leaves(person, space_id).await?);
        push::forget(person, &nanos).await?;
        telegram::accounts::leave(person, &nanos).await?;
        mail::accounts::leave(person, &nanos).await?;
        chat_apps::accounts::leave(person, &nanos).await?;
        tailnets::leave(person, &nanos).await?;
        own_computers::leave(person, &nanos).await?;
        leave_nobody_homeless(person).await?;

        let entry = if person == by {
            audit::by(by, Did::Left)
        } else {
            audit::by(by, Did::MemberRemoved).about(About::User, person.id())
        };
        entry.in_space(space_id).save().await?;

        Ok(Some((nanos, aftermath)))
    })
    .await?;

    let Some((nanos, aftermath)) = ended else {
        return Ok(false);
    };

    laravel::resolve::<Feed>().await?.moved(person);
    settle(space_id, &nanos, aftermath).await?;
    tasks::announce(space_id).await?;

    Ok(true)
}

/// Delete a space with everything in it, for everyone. Nobody can open it from this moment, and
/// `clear_deleted` removes what's left. Gives back `false` if it's the only one this person has.
pub async fn delete_space(space: &Space, by: impl Into<Person>) -> laravel::Result<bool> {
    let by = by.into();

    let ended = db::transaction(async |_tx| {
        if spaces::of(by).await?.len() < 2 {
            return Ok(None);
        }

        update!(Space::query().filter(Space::id.eq(space.id)) {
            deleted_at: Some(laravel::now().timestamp()),
        })
        .await?;

        let nanos = nanos_in(space.id).await?;
        let mut aftermath = Aftermath::default();

        for nano in &nanos {
            aftermath.add(delegation::end_all(nano, None).await?);

            Routine::query().filter(Routine::nano_id.eq(nano.id)).delete().await?;
        }

        let members: Vec<_> = of(space.id).await?.iter().map(Person::from).collect();

        for member in &members {
            push::forget(*member, &nanos).await?;
            telegram::accounts::leave(*member, &nanos).await?;
            mail::accounts::leave(*member, &nanos).await?;
            chat_apps::accounts::leave(*member, &nanos).await?;
            leave_nobody_homeless(*member).await?;
        }

        audit::by(by, Did::SpaceDeleted).save().await?;

        Ok(Some((aftermath, members)))
    })
    .await?;

    let Some((aftermath, members)) = ended else {
        return Ok(false);
    };

    let feed = laravel::resolve::<Feed>().await?;

    for member in members {
        feed.moved(member);
    }

    aftermath.interrupt().await?;
    feed.space_changed(space.id);

    // Its own task, because removing computers can be slow. The tick finishes it after a crash...
    task::background(async {
        clear_deleted(
            laravel::resolve::<Runner>().await?,
            laravel::resolve::<Sandbox>().await?,
        )
        .await
    })?;

    Ok(true)
}

/// Remove what deleted spaces still have. A nano that's busy or fails waits for the next time.
pub async fn clear_deleted(runner: Inject<Runner>, sandbox: Inject<Sandbox>) -> laravel::Result<()> {
    for space in Space::query().filter(!Space::deleted_at.is_null()).get().await? {
        for nano in nanos_in(space.id).await? {
            let Some(_worker) = runner.reserve(nano.id) else {
                continue;
            };

            // Someone else may have been first...
            let Some(nano) = Nano::find(nano.id).await? else {
                continue;
            };

            if let Err(error) = nanos::retire(nano, &sandbox, false, None).await {
                laravel::report(error);
            }
        }

        let groups = Group::query().filter(Group::space_id.eq(space.id));
        let groups: Vec<u64> = groups.pluck(Group::id).await?;

        let is_gone = db::transaction(async |_tx| {
            if !nanos_in(space.id).await?.is_empty() {
                return Ok(false);
            }

            Group::query().filter(Group::space_id.eq(space.id)).delete().await?;
            Memory::query().filter(Memory::space_id.eq(space.id)).delete().await?;
            audit::space_goes(space.id).await?;
            Space::query().filter(Space::id.eq(space.id)).delete().await?;

            Ok(true)
        })
        .await?;

        for group_id in groups.into_iter().filter(|_| is_gone) {
            uploads::remove_group(group_id).await?;
        }
    }

    Ok(())
}

async fn nanos_in(space_id: u64) -> laravel::Result<Vec<Nano>> {
    Nano::query()
        .filter(Nano::space_id.eq(space_id))
        .order_by(Nano::id.asc())
        .get()
        .await
}

async fn forget_choices(nanos: &[Nano], person: Person) -> laravel::Result<()> {
    let ids: Vec<u64> = nanos.iter().map(|nano| nano.id).collect();
    let user_id = person.id();

    NanoChoice::query()
        .filter(NanoChoice::user_id.eq(user_id))
        .filter(NanoChoice::nano_id.is_in(ids.clone()))
        .delete()
        .await?;

    // What's theirs stays with them, but not which nanos here may use it...
    for (choices, of, theirs) in [
        ("mcp_server_nano", "mcp_server_id", "mcp_servers"),
        ("nano_payment_card", "payment_card_id", "payment_cards"),
        ("nano_saved_login", "saved_login_id", "saved_logins"),
        ("coding_workplace_nano", "coding_workplace_id", "coding_workplaces"),
        ("nano_skill", "skill_id", "skills"),
    ] {
        db::table(choices)
            .filter(db::col("nano_id").is_in(ids.clone()))
            .filter(db::col(of).is_in(db::table(theirs).select(["id"]).filter(db::col("user_id").eq(user_id))))
            .delete()
            .await?;
    }

    Ok(())
}

/// Everyone always has a space, so there's always a page to show them.
async fn leave_nobody_homeless(person: Person) -> laravel::Result<()> {
    if spaces::of(person).await?.is_empty() {
        let user = User::find_or_fail(person.id()).await?;
        spaces::create(&spaces::own_name(&user.name), &user).await?;
    }

    Ok(())
}

/// Once it's saved: end what was running, and let those who were in line behind it have their turn.
async fn settle(space_id: u64, nanos: &[Nano], aftermath: Aftermath) -> laravel::Result<()> {
    aftermath.carry_out().await?;

    for nano in nanos {
        runs::start(nano).await?;
    }

    laravel::resolve::<Feed>().await?.space_changed(space_id);

    Ok(())
}
