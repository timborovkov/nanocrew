//! Well-known services with an MCP server of their own, to pick from in Settings.
//!
//! Each address is in the service's own documentation and answered when it was added here. Leave out
//! one where either can't be confirmed, and one that only lets in apps it chose itself.

use laravel::http::client::reqwest::Url;
use serde::Serialize;

use crate::models::SignIn;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Category {
    #[serde(rename = "Calendar and mail")]
    Calendar,
    #[serde(rename = "Files and notes")]
    Files,
    #[serde(rename = "Projects")]
    Projects,
    #[serde(rename = "Chat and customers")]
    Customers,
    #[serde(rename = "Payments")]
    Payments,
    #[serde(rename = "Development")]
    Development,
    #[serde(rename = "Knowledge")]
    Knowledge,
    /// One connection that reaches many services.
    #[serde(rename = "Data from many services")]
    Routers,
}

#[derive(Debug, Serialize)]
pub struct App {
    pub id: &'static str,
    pub name: &'static str,
    pub category: Category,
    pub about: &'static str,
    pub address: &'static str,
    /// The address where it only offers tools that read.
    pub read_only: Option<&'static str>,
    pub sign_in: SignIn,
    /// Where to get a token, for [`SignIn::Token`], or for whoever would rather not sign in.
    pub token_page: Option<&'static str>,
    /// Who someone has to register an app with first, for a service that doesn't take new ones by itself.
    /// It's the ID of a [`Registrar`](super::registrars::Registrar).
    pub registrar: Option<&'static str>,
    /// Other words people use for it.
    pub also: &'static [&'static str],
    /// What to ask for when someone signs in, where the service would otherwise suggest everything.
    #[serde(skip)]
    pub(super) scope: Option<&'static str>,
    /// A free tool that turns down a wrong key, for a server that lets everyone in and lists its tools
    /// whichever key it gets.
    #[serde(skip)]
    pub key_check: Option<&'static str>,
    /// For an app that costs its owner money, the tools that are known not to.
    #[serde(skip)]
    free: Option<&'static [&'static str]>,
    /// Other hosts where the same money can be spent, such as its API. Everything there costs.
    #[serde(skip)]
    costly_hosts: &'static [&'static str],
}

impl App {
    /// One that people sign in to with their account, and that needs nothing else.
    const fn new(
        id: &'static str,
        name: &'static str,
        category: Category,
        about: &'static str,
        address: &'static str,
    ) -> Self {
        Self {
            id,
            name,
            category,
            about,
            address,
            read_only: None,
            sign_in: SignIn::Oauth,
            token_page: None,
            registrar: None,
            also: &[],
            scope: None,
            key_check: None,
            free: None,
            costly_hosts: &[],
        }
    }

    const fn open(self) -> Self {
        Self {
            sign_in: SignIn::None,
            ..self
        }
    }

    const fn with_token_from(self, page: &'static str) -> Self {
        Self {
            sign_in: SignIn::Token,
            token_page: Some(page),
            ..self
        }
    }

    /// One that people sign in to, and that takes a token as well.
    const fn or_token_from(self, page: &'static str) -> Self {
        Self {
            token_page: Some(page),
            ..self
        }
    }

    const fn checks_key_with(self, tool: &'static str) -> Self {
        Self {
            key_check: Some(tool),
            ..self
        }
    }

    const fn read_only_at(self, address: &'static str) -> Self {
        Self {
            read_only: Some(address),
            ..self
        }
    }

    const fn registered_with(self, registrar: &'static str) -> Self {
        Self {
            registrar: Some(registrar),
            ..self
        }
    }

    const fn asks_for(self, scope: &'static str) -> Self {
        Self {
            scope: Some(scope),
            ..self
        }
    }

    const fn costs_except(self, free: &'static [&'static str]) -> Self {
        Self {
            free: Some(free),
            ..self
        }
    }

    const fn costs_at(self, costly_hosts: &'static [&'static str]) -> Self {
        Self { costly_hosts, ..self }
    }

    const fn also(self, also: &'static [&'static str]) -> Self {
        Self { also, ..self }
    }

    /// Whether using this tool of a server can cost its owner money, if this app is what's there. One
    /// that's new or has another name does, for all we know.
    pub fn is_costly(&self, address: &str, tool: &str) -> bool {
        host(address).is_some_and(|host| self.is_costly_at(&host, tool))
    }

    fn is_costly_at(&self, host_there: &str, tool: &str) -> bool {
        self.costly_hosts.contains(&host_there)
            || self.free.is_some_and(|free| !free.contains(&tool)) && host(self.address).as_deref() == Some(host_there)
    }
}

pub static APPS: &[App] = &[
    App::new(
        "google-calendar",
        "Google Calendar",
        Category::Calendar,
        "Look up, plan and change events.",
        "https://calendarmcp.googleapis.com/mcp/v1",
    )
    .registered_with("google")
    .asks_for(
        "https://www.googleapis.com/auth/calendar.calendarlist.readonly \
         https://www.googleapis.com/auth/calendar.events.freebusy \
         https://www.googleapis.com/auth/calendar.events.readonly \
         https://www.googleapis.com/auth/calendar.events",
    )
    .also(&["calendar", "gcal", "google"]),
    App::new(
        "gmail",
        "Gmail",
        Category::Calendar,
        "Search and read mail, and write drafts.",
        "https://gmailmcp.googleapis.com/mcp/v1",
    )
    .registered_with("google")
    .asks_for(
        "https://www.googleapis.com/auth/gmail.readonly \
         https://www.googleapis.com/auth/gmail.compose",
    )
    .also(&["mail", "email", "google mail", "google"]),
    App::new(
        "cal-com",
        "Cal.com",
        Category::Calendar,
        "Manage bookings and when you’re free.",
        "https://mcp.cal.com/mcp",
    )
    .also(&["cal", "calendar", "booking"]),
    App::new(
        "calendly",
        "Calendly",
        Category::Calendar,
        "Manage meetings people book with you.",
        "https://mcp.calendly.com/",
    )
    .also(&["calendar", "booking"]),
    App::new(
        "google-drive",
        "Google Drive",
        Category::Files,
        "Find and read files, and add new ones.",
        "https://drivemcp.googleapis.com/mcp/v1",
    )
    .registered_with("google")
    .asks_for(
        "https://www.googleapis.com/auth/drive.readonly \
         https://www.googleapis.com/auth/drive.file",
    )
    .also(&["drive", "gdrive", "docs", "google"]),
    App::new(
        "notion",
        "Notion",
        Category::Files,
        "Search, read and write pages and databases.",
        "https://mcp.notion.com/mcp",
    )
    .also(&["notes", "wiki"]),
    App::new(
        "airtable",
        "Airtable",
        Category::Files,
        "Read and change records in your bases.",
        "https://mcp.airtable.com/mcp",
    )
    .also(&["spreadsheet", "database"]),
    App::new(
        "granola",
        "Granola",
        Category::Files,
        "Look up notes from your meetings.",
        "https://mcp.granola.ai/mcp",
    )
    .also(&["meetings", "notes"]),
    App::new(
        "miro",
        "Miro",
        Category::Files,
        "Read and add to your boards.",
        "https://mcp.miro.com/",
    )
    .also(&["whiteboard"]),
    App::new(
        "linear",
        "Linear",
        Category::Projects,
        "Find, create and change issues and projects.",
        "https://mcp.linear.app/mcp",
    )
    .read_only_at("https://mcp.linear.app/mcp/readonly")
    .also(&["issues", "tasks"]),
    App::new(
        "atlassian",
        "Atlassian",
        Category::Projects,
        "Work with Jira issues and Confluence pages.",
        "https://mcp.atlassian.com/v2/mcp",
    )
    .also(&["jira", "confluence", "issues", "wiki"]),
    App::new(
        "asana",
        "Asana",
        Category::Projects,
        "Find, create and change tasks and projects.",
        "https://mcp.asana.com/v2/mcp",
    )
    .registered_with("asana")
    .also(&["tasks"]),
    App::new(
        "clickup",
        "ClickUp",
        Category::Projects,
        "Manage tasks and docs.",
        "https://mcp.clickup.com/mcp",
    )
    .also(&["tasks"]),
    App::new(
        "todoist",
        "Todoist",
        Category::Projects,
        "Manage your to-do lists.",
        "https://ai.todoist.net/mcp",
    )
    .also(&["tasks", "to-do", "todo"]),
    App::new(
        "slack",
        "Slack",
        Category::Customers,
        "Search and read messages, and send them.",
        "https://mcp.slack.com/mcp",
    )
    .registered_with("slack")
    .asks_for(
        "search:read.public search:read.private search:read.mpim search:read.im search:read.files \
         search:read.users channels:history groups:history mpim:history im:history users:read chat:write",
    )
    .also(&["messages"]),
    App::new(
        "hubspot",
        "HubSpot",
        Category::Customers,
        "Look up and change contacts, companies and deals.",
        "https://mcp.hubspot.com/",
    )
    .registered_with("hubspot")
    .also(&["crm"]),
    App::new(
        "attio",
        "Attio",
        Category::Customers,
        "Look up and change records in your CRM.",
        "https://mcp.attio.com/mcp",
    )
    .also(&["crm"]),
    App::new(
        "intercom",
        "Intercom",
        Category::Customers,
        "Look up conversations and customers.",
        "https://mcp.intercom.com/mcp",
    )
    .also(&["support"]),
    App::new(
        "stripe",
        "Stripe",
        Category::Payments,
        "Look up and manage payments, customers and invoices.",
        "https://mcp.stripe.com/",
    )
    .also(&["invoices", "billing"]),
    App::new(
        "square",
        "Square",
        Category::Payments,
        "Look up and manage orders, payments and items.",
        "https://mcp.squareup.com/mcp",
    )
    .also(&["shop", "point of sale"]),
    App::new(
        "github",
        "GitHub",
        Category::Development,
        "Work with repositories, issues and pull requests.",
        "https://api.githubcopilot.com/mcp/",
    )
    .read_only_at("https://api.githubcopilot.com/mcp/readonly")
    .with_token_from("https://github.com/settings/personal-access-tokens")
    .also(&["git", "code", "issues"]),
    App::new(
        "gitlab",
        "GitLab",
        Category::Development,
        "Work with projects, issues and merge requests on GitLab.com.",
        "https://gitlab.com/api/v4/mcp",
    )
    .also(&["git", "code", "issues"]),
    App::new(
        "sentry",
        "Sentry",
        Category::Development,
        "Look into errors and slow requests.",
        "https://mcp.sentry.dev/mcp",
    )
    .also(&["errors", "crashes"]),
    App::new(
        "supabase",
        "Supabase",
        Category::Development,
        "Manage projects and query their databases.",
        "https://mcp.supabase.com/mcp",
    )
    .also(&["postgres", "database"]),
    App::new(
        "neon",
        "Neon",
        Category::Development,
        "Manage and query Postgres databases.",
        "https://mcp.neon.tech/mcp",
    )
    .also(&["postgres", "database"]),
    App::new(
        "cloudflare",
        "Cloudflare",
        Category::Development,
        "Manage sites, Workers and other parts of your account.",
        "https://mcp.cloudflare.com/mcp",
    )
    .also(&["dns", "hosting"]),
    App::new(
        "posthog",
        "PostHog",
        Category::Development,
        "Ask about how people use your product.",
        "https://mcp.posthog.com/mcp",
    )
    .also(&["analytics"]),
    App::new(
        "railway",
        "Railway",
        Category::Development,
        "Deploy and look after your projects, and read their logs.",
        "https://mcp.railway.com/",
    )
    // It can start what's billed, and take down what's live. These only look...
    .costs_except(&[
        "whoami",
        "list-projects",
        "list-services",
        "list-deployments",
        "list-domains",
        "get-status",
        "environment-status",
        "describe-environment",
        "describe-service",
        "search-docs",
        "fetch-docs",
    ])
    .also(&["hosting", "deploy", "logs"]),
    App::new(
        "render",
        "Render",
        Category::Development,
        "Deploy and look after your services, and read their logs.",
        "https://mcp.render.com/mcp",
    )
    .with_token_from("https://dashboard.render.com/u/settings?add-api-key")
    .costs_except(&[])
    .also(&["hosting", "deploy", "logs"]),
    App::new(
        "digitalocean",
        "DigitalOcean",
        Category::Development,
        "Manage apps, Droplets, databases and other parts of your account.",
        "https://mcp.digitalocean.com/mcp",
    )
    .costs_except(&[])
    .also(&["hosting", "deploy", "droplets", "servers"]),
    App::new(
        "netlify",
        "Netlify",
        Category::Development,
        "Deploy and manage your sites.",
        "https://mcp.netlify.com/mcp",
    )
    .also(&["hosting", "deploy", "website"]),
    App::new(
        "planetscale",
        "PlanetScale",
        Category::Development,
        "Look into and query your databases.",
        "https://mcp.pscale.dev/mcp/planetscale",
    )
    .also(&["mysql", "postgres", "database"]),
    App::new(
        "prisma",
        "Prisma",
        Category::Development,
        "Manage and query Prisma Postgres databases.",
        "https://mcp.prisma.io/mcp",
    )
    .also(&["postgres", "database"]),
    App::new(
        "grafana",
        "Grafana Cloud",
        Category::Development,
        "Look into dashboards, metrics, logs and alerts.",
        "https://mcp.grafana.com/mcp",
    )
    .also(&["grafana", "metrics", "logs", "alerts"]),
    App::new(
        "wix",
        "Wix",
        Category::Development,
        "Build and manage your sites.",
        "https://mcp.wix.com/mcp",
    )
    .also(&["website"]),
    App::new(
        "firecrawl",
        "Firecrawl",
        Category::Knowledge,
        "Search the web and read pages. Free up to a daily limit.",
        "https://mcp.firecrawl.dev/v2/mcp",
    )
    .open()
    .also(&["web search", "scrape", "internet"]),
    App::new(
        "context7",
        "Context7",
        Category::Knowledge,
        "Up-to-date documentation for programming libraries.",
        "https://mcp.context7.com/mcp",
    )
    .open()
    .also(&["docs", "code"]),
    App::new(
        "deepwiki",
        "DeepWiki",
        Category::Knowledge,
        "Ask about public code on GitHub.",
        "https://mcp.deepwiki.com/mcp",
    )
    .open()
    .also(&["docs", "code"]),
    App::new(
        "hugging-face",
        "Hugging Face",
        Category::Knowledge,
        "Search models, datasets and papers.",
        "https://huggingface.co/mcp",
    )
    .open()
    .also(&["ai", "models"]),
    App::new(
        "microsoft-learn",
        "Microsoft Learn",
        Category::Knowledge,
        "Search Microsoft’s documentation.",
        "https://learn.microsoft.com/api/mcp",
    )
    .open()
    .also(&["azure", "docs"]),
    App::new(
        "treg",
        "Treg",
        Category::Routers,
        "Search, SEO, social and company data from many services. You pay for each use.",
        "https://treg.to/mcp/",
    )
    .or_token_from("https://treg.to/app")
    .checks_key_with("balance")
    .costs_except(&[
        "balance",
        "call_result",
        "catalog_get",
        "catalog_search",
        "my_tools",
        "resources_list",
        "task_status",
    ])
    .also(&["web search", "scrape", "enrichment", "ads"]),
    App::new(
        "monid",
        "Monid",
        Category::Routers,
        "Search, company data, calls, texts and more from many services. You pay for each use.",
        "https://mcp.monid.ai/v1",
    )
    // The ones its own guide for agents calls free, and that change nothing...
    .costs_except(&[
        "monid_balance",
        "monid_discover",
        "monid_get_run",
        "monid_inspect",
        "monid_list_resource_events",
        "monid_list_resources",
        "monid_list_runs",
        "monid_list_workspaces",
    ])
    .costs_at(&["api.monid.ai"])
    .also(&["web search", "scrape", "enrichment", "phone calls", "sms"]),
];

/// The app a saved server is, going by its address.
pub fn at(address: &str) -> Option<&'static App> {
    APPS.iter()
        .find(|app| app.address == address || app.read_only == Some(address))
}

/// The app from our list that Composio calls this, such as `googlecalendar`.
pub fn at_composio(slug: &str) -> Option<&'static App> {
    APPS.iter().find(|app| is_same(app.id, slug))
}

/// Whether two names are the same but for how they're put together.
pub fn is_same(one: &str, other: &str) -> bool {
    let plain = |name: &str| -> String {
        name.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };

    plain(one) == plain(other)
}

/// Whether using this tool of a saved server can cost its owner money.
pub fn is_costly(address: &str, tool: &str) -> bool {
    host(address).is_some_and(|host| APPS.iter().any(|app| app.is_costly_at(&host, tool)))
}

/// Where an address leads, however it's written.
fn host(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;

    Some(url.host_str()?.trim_end_matches('.').to_owned())
}

/// The apps someone means: the one with that name, or else all that go by it.
pub fn named(text: &str) -> Vec<&'static App> {
    let text = text.trim().to_lowercase();
    let exact = APPS
        .iter()
        .find(|app| app.id == text || app.name.to_lowercase() == text);

    exact.map_or_else(
        || APPS.iter().filter(|app| app.also.contains(&text.as_str())).collect(),
        |app| vec![app],
    )
}

/// What to ask for at this address, instead of everything it lists.
pub fn scope_at(address: &str) -> Option<&'static str> {
    at(address)?.scope
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::services::addresses::Address;

    #[test]
    fn an_app_goes_by_more_than_its_name() {
        let ids = |text| named(text).iter().map(|app| app.id).collect::<Vec<_>>();

        assert_eq!(ids(" google calendar "), ["google-calendar"]);
        assert_eq!(ids("Jira"), ["atlassian"]);
        assert_eq!(ids("calendar"), ["google-calendar", "cal-com", "calendly"]);
        assert!(ids("https://evil.test/mcp").is_empty());
    }

    #[test]
    fn every_tool_costs_money_that_is_not_known_to_be_free() {
        const PAID: App =
            App::new("paid", "Paid", Category::Knowledge, "", "https://mcp.paid.test/mcp/").costs_except(&["balance"]);
        const PLAIN: App = App::new("plain", "Plain", Category::Knowledge, "", "https://mcp.plain.test/mcp");

        for address in [
            "https://mcp.paid.test/mcp/",
            "https://mcp.paid.test/mcp",
            "https://MCP.Paid.test./mcp",
            "https://mcp.paid.test:443/v2",
        ] {
            for tool in ["call", "call_v2", "Balance", "balance_2", ""] {
                assert!(PAID.is_costly(address, tool), "{address} {tool}");
            }

            assert!(!PAID.is_costly(address, "balance"));
            assert!(!PLAIN.is_costly(address, "call"));
        }

        assert!(!PAID.is_costly("https://paid.test/mcp", "call"));
        assert!(!PLAIN.is_costly("https://mcp.plain.test/mcp", "call"));
    }

    #[test]
    fn whatever_monid_can_do_for_money_costs_money() {
        let address = named("monid")[0].address;

        for tool in [
            "monid_run",
            "monid_topup",
            "monid_redeem_promo_code",
            "monid_release_resource",
            "monid_get_resource_external",
            "monid_dispute",
            "a_new_one",
        ] {
            assert!(is_costly(address, tool), "{tool}");
        }

        assert!(!is_costly(address, "monid_balance"));

        // Its API has other tools, whatever they're called...
        for address in ["https://api.monid.ai/v1", "https://API.monid.ai.:443"] {
            for tool in ["post_v1_run", "monid_balance"] {
                assert!(is_costly(address, tool), "{address} {tool}");
            }
        }
    }

    #[test]
    fn what_can_start_a_server_costs_money() {
        let railway = named("railway")[0].address;

        for tool in [
            "create-service",
            "redeploy",
            "set-variables",
            "delete-service",
            "a-new-one",
        ] {
            assert!(is_costly(railway, tool), "{tool}");
        }

        assert!(!is_costly(railway, "list-projects"));

        for app in ["render", "digitalocean"] {
            assert!(is_costly(named(app)[0].address, "list_services"), "{app}");
        }
    }

    #[test]
    fn someone_is_asked_for_no_more_than_the_tools_need() {
        let calendar = named("google calendar")[0];
        let scope = scope_at(calendar.address).unwrap_or_default();
        let scopes: Vec<_> = scope.split(' ').collect();

        assert!(scopes.iter().any(|scope| scope.ends_with("/auth/calendar.events")));
        assert!(!scope.contains("acls") && !scopes.iter().any(|scope| scope.ends_with("/auth/calendar")));
    }

    #[test]
    fn every_app_can_be_connected() {
        let mut ids = HashSet::new();
        let mut names = HashSet::new();

        for app in APPS {
            assert!(
                ids.insert(app.id) && names.insert(app.name),
                "{} is there twice",
                app.id
            );
            assert!(app.name.len() <= 60);
            assert!(app.sign_in != SignIn::Token || app.token_page.is_some(), "{}", app.id);
            // Nobody should pay for a check...
            assert!(
                app.key_check.is_none_or(|tool| !app.is_costly(app.address, tool)),
                "{}",
                app.id
            );

            for address in std::iter::once(app.address).chain(app.read_only) {
                // Written as it's saved, or `at` wouldn't know it again...
                let saved = Address::parse_exact(address, false).map(|address| address.url);
                assert_eq!(saved.as_deref(), Ok(address));
            }

            if let Some(page) = &app.token_page {
                assert!(page.starts_with("https://"), "{page}");
            }
        }
    }
}
