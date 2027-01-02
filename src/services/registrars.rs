//! Companies that only let in apps someone registered with them. One app there works for all of a
//! company's services, so whoever runs an install registers it once.

use laravel::container::singleton;
use serde::Serialize;

use super::apps::APPS;
use super::mcp::oauth::{Found, MICROSOFT};

/// A company whose services want a registered app.
#[derive(Clone, Debug, Serialize)]
pub struct Registrar {
    pub id: String,
    pub name: String,
    /// What the app has to be allowed to ask people for, where that's set there too.
    pub scopes: Vec<String>,
    /// What its sign-in calls itself, to the letter. The app's secret goes nowhere else.
    #[serde(skip)]
    pub issuer: String,
    /// Its services, by where they are.
    #[serde(skip)]
    pub addresses: Vec<String>,
    /// How each client ID there ends, to notice when someone copied something else.
    #[serde(skip)]
    pub id_ends_with: Option<&'static str>,
    /// Whether its client IDs are UUIDs. Then a secret that is one is the secret's ID, copied by mistake.
    #[serde(skip)]
    pub has_uuids: bool,
    /// How people sign in, where its services don't say so themselves.
    #[serde(skip)]
    pub sign_in: Option<Found>,
}

/// All of them.
pub struct Registrars(pub Vec<Registrar>);

impl Registrar {
    /// Each issuer is what the company's services answered with when it was added here.
    fn known(id: &str, name: &str, issuer: &str) -> Self {
        let apps = || APPS.iter().filter(move |app| app.registrar == Some(id));
        let mut scopes: Vec<String> = Vec::new();

        for scope in apps().filter_map(|app| app.scope).flat_map(|scope| scope.split(' ')) {
            if !scopes.iter().any(|known| known == scope) {
                scopes.push(scope.to_owned());
            }
        }

        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            scopes,
            issuer: issuer.to_owned(),
            addresses: apps()
                .flat_map(|app| std::iter::once(app.address).chain(app.read_only))
                .map(str::to_owned)
                .collect(),
            id_ends_with: None,
            has_uuids: false,
            sign_in: None,
        }
    }
}

impl Registrars {
    fn known() -> Self {
        Self(vec![
            Registrar {
                id_ends_with: Some(".apps.googleusercontent.com"),
                ..Registrar::known("google", "Google", "https://accounts.google.com")
            },
            Registrar {
                has_uuids: true,
                sign_in: Some(Found::microsoft()),
                ..Registrar::known("microsoft", "Microsoft", MICROSOFT)
            },
            Registrar::known("slack", "Slack", "https://mcp.slack.com"),
            Registrar::known("hubspot", "HubSpot", "https://mcp.hubspot.com"),
            Registrar::known("asana", "Asana", "https://app.asana.com"),
        ])
    }

    /// The company whose service is at this address. Only the addresses in our own list count, because
    /// anyone can run a server that sends people to a company's sign-in.
    pub fn at(&self, address: &str) -> Option<&Registrar> {
        self.0
            .iter()
            .find(|registrar| registrar.addresses.iter().any(|known| known == address))
    }

    pub fn named(&self, id: &str) -> Option<&Registrar> {
        self.0.iter().find(|registrar| registrar.id == id)
    }
}

#[singleton]
async fn registrars() -> laravel::Result<Registrars> {
    Ok(Registrars::known())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_app_that_needs_one_has_its_registrar() {
        let registrars = Registrars::known();

        for app in APPS {
            let registrar = registrars.at(app.address).map(|registrar| registrar.id.as_str());

            assert_eq!(registrar, app.registrar, "{}", app.id);
        }

        assert!(registrars.0.iter().all(|registrar| !registrar.addresses.is_empty()));
    }

    #[test]
    fn a_company_is_only_known_by_the_addresses_in_our_list() {
        let registrars = Registrars::known();

        assert!(registrars.at("https://gmailmcp.googleapis.com/mcp/v1").is_some());

        for address in [
            "https://gmailmcp.googleapis.com/mcp/v1/",
            "https://gmailmcp.googleapis.com.evil.test/mcp/v1",
            "https://evil.test/mcp/v1",
        ] {
            assert!(registrars.at(address).is_none(), "{address}");
        }
    }

    #[test]
    fn one_google_app_asks_for_what_all_its_services_need() {
        let registrars = Registrars::known();
        let google = registrars.named("google").expect("Google");

        for part in ["calendar.events", "gmail.compose", "gmail.modify", "drive.file"] {
            assert!(google.scopes.iter().any(|scope| scope.ends_with(part)), "{part}");
        }
    }
}
