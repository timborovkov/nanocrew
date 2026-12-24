use std::collections::HashMap;

use laravel::container::singleton;
use tokio::sync::watch;

use crate::models::{Nano, Person, User};

/// Who is using which nano's browser or desktop. Both count as one, and what they type there is for nobody else's eyes.
#[derive(Clone, Default)]
pub struct Controls {
    held: watch::Sender<HashMap<u64, Holder>>,
}

#[derive(Clone)]
struct Holder {
    person: Person,
    name: String,
}

/// Control of one nano's screens. Dropping it gives that back.
pub struct Control {
    controls: Controls,
    nano_id: u64,
}

impl Controls {
    /// Only for whoever holds the nano with `Runner::reserve`, so there's never more than one.
    pub fn take(&self, nano: &Nano, user: &User) -> Control {
        let holder = Holder {
            person: user.into(),
            name: user.name.clone(),
        };
        self.held.send_modify(|held| {
            held.insert(nano.id, holder);
        });

        Control {
            controls: self.clone(),
            nano_id: nano.id,
        }
    }

    /// The name of someone other than this person who's using a nano's computer.
    pub fn other_than(&self, person: impl Into<Person>, nano: &Nano) -> Option<String> {
        other(&self.held.borrow(), person.into(), nano)
    }

    /// Wait until someone other than this person uses a nano's computer. Returns their name.
    pub async fn until_taken(&self, person: impl Into<Person>, nano: &Nano) -> String {
        let person = person.into();
        let mut held = self.held.subscribe();

        loop {
            if let Some(name) = other(&held.borrow_and_update(), person, nano) {
                return name;
            }

            if held.changed().await.is_err() {
                // The server is going down, and nobody takes control any more...
                std::future::pending::<()>().await;
            }
        }
    }
}

fn other(held: &HashMap<u64, Holder>, person: Person, nano: &Nano) -> Option<String> {
    held.get(&nano.id)
        .filter(|holder| holder.person != person)
        .map(|holder| holder.name.clone())
}

impl Drop for Control {
    fn drop(&mut self) {
        self.controls.held.send_modify(|held| {
            held.remove(&self.nano_id);
        });
    }
}

#[singleton]
async fn controls() -> laravel::Result<Controls> {
    Ok(Controls::default())
}
