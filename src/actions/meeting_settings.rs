//! Which service brings nanos into meetings. Only whoever runs the install chooses it, and it's off until then.

use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::model::{create, update};

use crate::actions::devices::Login;
use crate::actions::meetings;
use crate::models::{Meeting, MeetingService, MeetingSetting, Person, User};
use crate::services::addresses::Address;
use crate::services::meetings::{Service, Trouble};

/// What's wrong with a choice, by the field it's about.
pub enum BadChoice {
    Address(String),
    Key(String),
}

pub async fn saved() -> laravel::Result<Option<MeetingSetting>> {
    MeetingSetting::query().order_by(MeetingSetting::id.asc()).first().await
}

/// The service that this person's nanos may use, if there's one.
pub async fn for_person(person: Person) -> laravel::Result<Option<MeetingSetting>> {
    let Some(setting) = saved().await? else {
        return Ok(None);
    };
    let may_use = setting.shared || User::runs_install(person.id()).await?;

    Ok(may_use.then_some(setting))
}

impl MeetingSetting {
    /// None if the key can't be read any more, which happens after `APP_KEY` changes.
    pub fn open(&self) -> Option<Service> {
        let key = decrypt_string(&self.encrypted_key).ok()?;

        Some(Service::new(self.service, self.address.clone(), key))
    }

    /// Whether it's still the one that a meeting was joined with.
    pub fn is_of(&self, meeting: &Meeting) -> bool {
        self.service == meeting.service && self.address == meeting.address
    }
}

/// Use this service from now on, or say why that can't work. Without a key it keeps the one it has.
pub async fn choose(
    login: &Login,
    kind: MeetingService,
    address: Option<&str>,
    key: Option<&str>,
    shared: bool,
) -> laravel::Result<Result<(), BadChoice>> {
    let before = saved().await?;
    let own = match kind {
        MeetingService::OwnVexa => match Address::parse(address.unwrap_or_default(), true) {
            Ok(own) => own.url,
            Err(problem) => return Ok(Err(BadChoice::Address(problem.to_owned()))),
        },
        _ => String::new(),
    };
    let key = match key.map(str::trim).filter(|key| !key.is_empty()) {
        // It goes in a header, so only what fits in one...
        Some(key) if key.len() < 8 || !key.chars().all(|c| c.is_ascii_graphic()) => {
            return Ok(Err(BadChoice::Key(
                "That doesn’t look like a key. Copy all of it.".to_owned(),
            )));
        }
        Some(key) => key.to_owned(),
        None => {
            let kept = before
                .as_ref()
                // A key for one server is none for another...
                .filter(|before| before.service == kind && (own.is_empty() || before.address == own))
                .and_then(|before| decrypt_string(&before.encrypted_key).ok());

            match kept {
                Some(key) => key,
                None => return Ok(Err(BadChoice::Key(format!("{} needs a key.", kind.label())))),
            }
        }
    };
    let address = match Service::check(kind, &own, &key).await {
        Ok(address) => address,
        Err(Trouble::BadKey) => {
            return Ok(Err(BadChoice::Key(format!("{} doesn’t take this key.", kind.label()))));
        }
        Err(trouble) => return Ok(Err(BadChoice::Key(trouble.explain(kind)))),
    };

    // Nobody can get a nano out of a call any more once the key for that is gone...
    if before
        .as_ref()
        .is_some_and(|before| before.service != kind || before.address != address)
    {
        meetings::leave_all().await?;
    }

    let encrypted_key = encrypt_string(&key)?;

    login
        .transaction(async || {
            match saved().await? {
                Some(mut setting) => {
                    update!(setting {
                        service: kind,
                        address: address,
                        encrypted_key: encrypted_key,
                        shared: shared,
                    })
                    .await?;
                }
                None => {
                    create!(MeetingSetting {
                        service: kind,
                        address: address,
                        encrypted_key: encrypted_key,
                        shared: shared,
                    })
                    .await?;
                }
            }

            Ok(())
        })
        .await?;

    Ok(Ok(()))
}

/// Turn it off, and forget the key. Nanos that are in a meeting leave it first.
pub async fn turn_off() -> laravel::Result<()> {
    meetings::leave_all().await?;

    MeetingSetting::query().delete().await?;

    Ok(())
}
