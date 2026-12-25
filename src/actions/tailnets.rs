//! A nano's computer in someone's own Tailscale network. The nano can get to what that network lets it, for
//! everyone in its space, until someone there ends it or whoever connected it leaves.

use laravel::str::Str;
use laravel::{db, task};

use crate::actions::devices::Login;
use crate::models::{Computer, Nano, Person, User};
use crate::services::sandbox::{NotJoined, Sandbox, Tailnet};

/// How the keys start that let in one device. Others, for Tailscale's API, may do far more.
const KEY: &str = "tskey-auth-";

/// Why a computer wasn't connected, for the person who tried.
pub struct Refusal(pub &'static str);

/// Connect a nano's computer. The key is used once and never saved.
pub async fn connect(
    nano: &Nano,
    user: &User,
    login: &Login,
    key: &str,
    sandbox: &Sandbox,
) -> laravel::Result<Result<(), Refusal>> {
    let key = key.trim();

    if !key.starts_with(KEY) || !key.chars().all(|c| c.is_ascii_graphic()) {
        return Ok(Err(Refusal(
            "That’s not an auth key. One starts with tskey-auth-. Copy it again.",
        )));
    }

    if !sandbox.is_online() {
        return Ok(Err(Refusal("Computers have no internet access here.")));
    }

    let _on = sandbox.keep_on(&nano.sandbox).await?;

    if let Err(why) = sandbox.join_tailnet(&nano.sandbox, &device(nano), key).await? {
        // Whatever it was in before is gone too...
        sandbox.note_tailnet(&nano.sandbox, None).await?;

        return Ok(Err(Refusal(explain(why))));
    }

    // They may have been logged out or removed meanwhile, or the computer was reset...
    let saved = login
        .transaction(async || {
            let may = super::spaces::role(user, nano.space_id).await?.is_some();

            Ok(may && sandbox.note_tailnet(&nano.sandbox, Some(user.id)).await?)
        })
        .await;

    if !matches!(saved, Ok(true)) {
        sandbox.leave_tailnet(&nano.sandbox).await?;
        saved?;

        return Ok(Err(Refusal("This computer was just reset. Try again.")));
    }

    Ok(Ok(()))
}

/// Take a nano's computer out of the network, and have that forget it.
pub async fn disconnect(nano: &Nano, sandbox: &Sandbox) -> laravel::Result<()> {
    let _on = sandbox.keep_on(&nano.sandbox).await?;
    sandbox.leave_tailnet(&nano.sandbox).await?;
    sandbox.note_tailnet(&nano.sandbox, None).await?;

    Ok(())
}

/// Forget the networks that someone who leaves connected these nanos to. Call it in the transaction that takes
/// them out.
pub async fn leave(person: Person, nanos: &[Nano]) -> laravel::Result<()> {
    let names: Vec<_> = nanos.iter().map(|nano| nano.sandbox.clone()).collect();
    let theirs = Computer::query()
        .filter(Computer::sandbox.is_in(names))
        .filter(Computer::tailnet_by.eq(person.id()))
        .get()
        .await?;

    for computer in theirs {
        // From now on it doesn't come back by itself, whatever happens to the rest...
        Computer::query()
            .filter(Computer::id.eq(computer.id))
            .update()
            .tailnet_by(None::<u64>)
            .await?;

        db::after_commit(async move || {
            task::background(async move {
                let sandbox = laravel::resolve::<Sandbox>().await?;
                let _on = sandbox.keep_on(&computer.sandbox).await?;

                sandbox.leave_tailnet(&computer.sandbox).await
            })?;

            Ok(())
        })
        .await?;
    }

    Ok(())
}

/// Whether someone connected the computer that a nano has now.
pub async fn is_connected(nano: &Nano, sandbox: &Sandbox) -> laravel::Result<bool> {
    Computer::query()
        .filter(Computer::sandbox.eq(&nano.sandbox))
        .filter(Computer::place.eq(sandbox.place()))
        .filter(!Computer::tailnet_by.is_null())
        .exists()
        .await
}

/// What the Computer panel shows. Nothing if computers have no internet access.
pub async fn shown(nano: &Nano, is_on: bool, sandbox: &Sandbox) -> laravel::Result<Option<Tailnet>> {
    if !sandbox.is_online() {
        return Ok(None);
    }

    if !is_connected(nano, sandbox).await? {
        return Ok(Some(Tailnet::Off));
    }

    if !is_on {
        return Ok(Some(Tailnet::Asleep));
    }

    Ok(Some(
        sandbox.tailnet(&nano.sandbox).await.unwrap_or(Tailnet::Connecting),
    ))
}

/// What the device is called there, so its owner knows it in Tailscale's list.
fn device(nano: &Nano) -> String {
    let name: String = nano.name.slug().chars().take(40).collect();
    let name = name.trim_matches('-');

    if name.is_empty() {
        "nano".to_owned()
    } else {
        format!("nano-{name}")
    }
}

const fn explain(why: NotJoined) -> &'static str {
    match why {
        NotJoined::OldImage => {
            "This computer’s image has no Tailscale yet. Build or download it again, as docs/computers.md says."
        }
        NotJoined::BadKey => "Tailscale didn’t take that key. It may be used or expired. Make a new one.",
        NotJoined::NoTag => {
            "That key has no tag, so the nano could reach everything you can. Make one with a tag, such as tag:nano."
        }
        NotJoined::NoAnswer => "Tailscale didn’t answer. Try again with a new key.",
    }
}
