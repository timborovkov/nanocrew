use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};

use crate::actions::approvals::Gate;
use crate::actions::devices::Login;
use crate::models::{Person, Run, SearchService, SearchSetting, User};
use crate::services::addresses::Address;
use crate::services::search::{Found, Lookup, ServicePage, built_in, firecrawl, keenable, monid, searxng, treg};

/// How many searches and pages one request may pay for, with everything it leads to.
const MAX_PAID: u32 = 10;

/// How far back the settings page counts.
const LATELY: SignedDuration = SignedDuration::from_hours(30 * 24);

const OFF: &str = "Web search is turned off for your owner. Whoever installed Nanocrew can turn it on in Settings, under \
    Web search.";

/// What a search found, and who was asked.
pub struct Results {
    pub service: &'static str,
    pub results: Vec<Found>,
    pub cost: Option<String>,
    /// What to know about them, such as that not everyone who should have looked did.
    pub note: Option<&'static str>,
}

/// Where searches go.
#[derive(Default)]
pub struct Current {
    pub service: SearchService,
    pub address: Option<String>,
    pub encrypted_key: Option<String>,
    /// Whether the others on this install may use what costs money too.
    pub shared: bool,
}

/// What's wrong with a choice, by the field it's about.
pub enum BadChoice {
    Service(String),
    Address(String),
    Key(String),
}

pub async fn current() -> laravel::Result<Current> {
    Ok(saved()
        .await?
        .map(|setting| Current {
            service: setting.service,
            address: setting.address,
            encrypted_key: setting.encrypted_key,
            shared: setting.shared,
        })
        .unwrap_or_else(Current::unchosen))
}

/// Where this person's searches go. What costs money is only for whoever pays, unless they said
/// otherwise. For the others it's as if nobody had chosen.
pub async fn current_for(person: Person) -> laravel::Result<Current> {
    let current = current().await?;
    let may_use = !current.costs() || current.shared || User::runs_install(person.id()).await?;

    Ok(if may_use { current } else { Current::unchosen() })
}

/// Whether this person's nanos can search at all.
pub async fn is_on_for(person: Person) -> laravel::Result<bool> {
    Ok(current_for(person).await?.service != SearchService::Off)
}

/// Send searches somewhere else from now on, or say why that can't work. Without a key, a service keeps
/// the one it has.
pub async fn choose(
    login: &Login,
    service: SearchService,
    address: Option<&str>,
    key: Option<&str>,
    shared: bool,
) -> laravel::Result<Result<(), BadChoice>> {
    let current = current().await?;
    let mut own = None;
    let mut encrypted_key = None;

    match service {
        SearchService::BuiltIn if !built_in::is_here() => {
            return Ok(Err(BadChoice::Service(
                "Only Nanocrew’s own image comes with it.".to_owned(),
            )));
        }
        SearchService::Off | SearchService::BuiltIn | SearchService::Keenable => {}
        SearchService::Searxng => {
            let server = match own_server(address.unwrap_or_default()) {
                Ok(server) => server,
                Err(problem) => return Ok(Err(BadChoice::Address(problem.to_owned()))),
            };

            if let Err(problem) = searxng::check(&server).await {
                return Ok(Err(BadChoice::Address(problem)));
            }

            own = Some(server.url);
        }
        SearchService::Firecrawl | SearchService::Treg | SearchService::Monid => {
            let key = key.map(str::trim).filter(|key| !key.is_empty());

            encrypted_key = match key {
                Some(key) if !is_key(key) => {
                    return Ok(Err(BadChoice::Key(
                        "That doesn’t look like a key. Copy all of it.".to_owned(),
                    )));
                }
                Some(key) => Some(encrypt_string(key)?),
                None => current.encrypted_key.filter(|_| current.service == service),
            };

            if service.needs_key() && encrypted_key.is_none() {
                return Ok(Err(BadChoice::Key(format!("{} needs a key.", service.label()))));
            }
        }
    }

    let shared = shared && encrypted_key.is_some();

    login
        .transaction(async || {
            match saved().await? {
                Some(mut setting) => {
                    update!(setting {
                        service: service,
                        address: own,
                        encrypted_key: encrypted_key,
                        shared: shared,
                    })
                    .await?;
                }
                None => {
                    create!(SearchSetting {
                        service: service,
                        address: own,
                        encrypted_key: encrypted_key,
                        shared: shared,
                    })
                    .await?;
                }
            }

            Ok(())
        })
        .await?;

    // If someone else's searches still go there, the next one starts it again...
    if service != SearchService::BuiltIn {
        built_in::stop().await;
    }

    Ok(Ok(()))
}

/// Forget the saved key. Searches still go to the same service, if it works without one.
pub async fn forget_key() -> laravel::Result<()> {
    if let Some(mut setting) = saved().await? {
        update!(setting {
            encrypted_key: None::<String>,
            shared: false,
        })
        .await?;
    }

    Ok(())
}

/// Search the web with the service that was chosen. If it fails, no other one gets the words. Pages of
/// sites the owner blocked are left out.
pub async fn search(gate: &Gate, query: &str) -> laravel::Result<Results> {
    let query = query.trim();
    let current = current_for(gate.person()).await?;
    let service = current.service;
    let key = current.key()?;

    if key.is_some() {
        pay(gate).await?;
    }

    let free = |found| Lookup { found, cost: None };
    let mut note = None;
    let answer = match service {
        SearchService::Off => Err(OFF.to_owned()),
        SearchService::BuiltIn => built_in::search(query).await.map(|(found, incomplete)| {
            note = incomplete;
            free(found)
        }),
        SearchService::Keenable => keenable::search(query).await.map(free),
        SearchService::Searxng => match own_server(&current.address.unwrap_or_default()) {
            Ok(server) => searxng::search(&server, query).await.map(free),
            Err(problem) => Err(problem.to_owned()),
        },
        SearchService::Firecrawl => firecrawl::search(key.as_deref(), query).await,
        SearchService::Treg => treg::search(key.as_deref().unwrap_or_default(), query).await,
        SearchService::Monid => monid::search(key.as_deref().unwrap_or_default(), query).await,
    };
    let Lookup { mut found, cost } = answer.map_err(|reason| laravel::abort_with(422, reason))?;
    found.retain(|found| !gate.blocks(&found.address));

    Ok(Results {
        service: service.label(),
        results: found,
        cost,
        note,
    })
}

/// Which service may get the address of a page this person's nanos want to read.
pub async fn page_reader(person: Person) -> laravel::Result<Option<&'static str>> {
    let current = current_for(person).await?;

    Ok(current.reads_pages().then(|| current.service.label()))
}

/// Have the service that was chosen read a page that Nanocrew can't, if it's one that does that. Check
/// the address first, because this doesn't.
pub async fn read_page(gate: &Gate, address: &str) -> laravel::Result<Option<(&'static str, Lookup<ServicePage>)>> {
    let current = current_for(gate.person()).await?;
    let service = current.service;

    if !current.reads_pages() {
        return Ok(None);
    }

    let key = current.key()?;

    if key.is_some() {
        pay(gate).await?;
    }

    let page = match service {
        SearchService::Treg => treg::read(key.as_deref().unwrap_or_default(), address).await,
        SearchService::Monid => monid::read(key.as_deref().unwrap_or_default(), address).await,
        _ => firecrawl::read(key.as_deref(), address).await,
    };

    page.map(|page| Some((service.label(), page)))
        .map_err(|reason| laravel::abort_with(422, reason))
}

/// How many searches and pages of the last 30 days cost money, for everyone on this install.
pub async fn paid_lately() -> laravel::Result<u64> {
    let since = Timestamp::from(laravel::now()) - LATELY;
    let paid = Run::query()
        .filter(Run::created_at.ge(since))
        .filter(Run::paid_lookups.gt(0))
        .pluck(Run::paid_lookups)
        .await?;

    Ok(paid.into_iter().map(u64::from).sum())
}

/// Count something that costs money before it's asked for, or refuse it once the request had its
/// share. A nano could get more by asking another one, so all that one request leads to counts together.
async fn pay(gate: &Gate) -> laravel::Result<()> {
    let counted = match gate.run_id() {
        Some(run_id) => {
            db::query!(
                "UPDATE runs SET paid_lookups = paid_lookups + 1 WHERE id = {run_id} AND {MAX_PAID} > (
                    SELECT SUM(other.paid_lookups) FROM runs AS other
                    WHERE other.id = runs.id OR (runs.chain != '' AND other.chain = runs.chain)
                )"
            )
            .update()
            .await?
        }
        None => 0,
    };

    if counted == 0 {
        return Err(laravel::abort_with(
            422,
            format!(
                "All {MAX_PAID} paid searches and pages that one request gets are used up, so this wasn't done. Go on \
                 with what you have, and tell your owner what's missing."
            ),
        ));
    }

    Ok(())
}

impl Current {
    /// Before anyone chose. The search in Nanocrew's image keeps nothing and says nothing about who asks.
    /// Without that image they're off, because any other service would get the words.
    fn unchosen() -> Self {
        Self {
            service: if built_in::is_here() {
                SearchService::BuiltIn
            } else {
                SearchService::Off
            },
            ..Self::default()
        }
    }

    /// Whether someone pays for each search.
    fn costs(&self) -> bool {
        self.encrypted_key.is_some() || self.service.needs_key()
    }

    /// Whether it also reads pages that Nanocrew can't.
    fn reads_pages(&self) -> bool {
        match self.service {
            SearchService::Firecrawl => true,
            SearchService::Treg | SearchService::Monid => self.encrypted_key.is_some(),
            SearchService::Off | SearchService::BuiltIn | SearchService::Keenable | SearchService::Searxng => false,
        }
    }

    fn key(&self) -> laravel::Result<Option<String>> {
        if self.service.needs_key() && self.encrypted_key.is_none() {
            return Err(laravel::abort_with(
                422,
                format!(
                    "{} needs a key, and none is saved, so this wasn't done. Whoever installed Nanocrew can enter one \
                     in Settings, under Web search.",
                    self.service.label()
                ),
            ));
        }

        let key = self.encrypted_key.as_deref().map(decrypt_string).transpose();

        key.map_err(|_| {
            laravel::abort_with(
                422,
                format!(
                    "The saved key for {} can't be read any more, so this wasn't done. Whoever installed Nanocrew can \
                     enter it again in Settings, under Web search.",
                    self.service.label()
                ),
            )
        })
    }
}

/// It goes in a header, so only what fits in one.
fn is_key(key: &str) -> bool {
    key.len() >= 8 && key.chars().all(|c| c.is_ascii_graphic())
}

/// Only whoever installed Nanocrew can save one, so it may be on their own network.
fn own_server(address: &str) -> Result<Address, &'static str> {
    Address::parse(address, true)
}

async fn saved() -> laravel::Result<Option<SearchSetting>> {
    SearchSetting::query().order_by(SearchSetting::id.asc()).first().await
}
