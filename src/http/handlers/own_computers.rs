use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::keychain::Access;
use crate::actions::own_computers::{self, BadComputer};
use crate::actions::spaces;
use crate::models::{About, Did, OwnComputer, OwnComputerPolicy, User};

#[laravel::input]
#[validate(authorize(OwnComputerPolicy::manage, route))]
pub struct EditComputer {
    #[validate(required, max_length(80))]
    pub name: String,
    #[validate(max_length(500))]
    pub note: Option<String>,
    pub all_nanos: bool,
    #[validate(max_items(1000))]
    pub nano_ids: Vec<u64>,
    pub asks: bool,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render(
        "Settings/MyComputers",
        props! {
            computers => own_computers::cards(&user).await?,
            nanos => spaces::choices(&user).await?,
            version => env!("CARGO_PKG_VERSION"),
        },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    own_computer: OwnComputer,
    session: Session,
    Valid(input): Valid<EditComputer>,
) -> laravel::Result<Redirect> {
    let access = Access {
        all_nanos: input.all_nanos,
        nano_ids: &input.nano_ids,
        asks: input.asks,
    };
    let note = input.note.as_deref().unwrap_or_default();
    let login = Login::of(&session);

    match own_computers::change(&own_computer, &login, &input.name, note, &access).await? {
        Ok(()) => {
            audit::by(&user, Did::OwnComputerChanged)
                .about(About::OwnComputer, own_computer.id)
                .save()
                .await?;

            Ok(redirect!(index))
        }
        Err(BadComputer::Name) => invalid!(name => "Another of your computers has this name."),
    }
}

pub async fn destroy(Authenticated(user): Authenticated<User>, own_computer: OwnComputer) -> laravel::Result<Redirect> {
    user.authorize(OwnComputerPolicy::manage, &own_computer).await?;

    let id = own_computer.id;
    own_computers::disconnect(own_computer).await?;

    audit::by(&user, Did::OwnComputerRemoved)
        .about(About::OwnComputer, id)
        .save()
        .await?;

    Ok(redirect!(index))
}
