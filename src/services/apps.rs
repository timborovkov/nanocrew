//! Well-known services with an MCP server of their own, to pick from in Settings.
//!
//! Each address is in the service's own documentation and answered when it was added here. Leave out
//! one where either can't be confirmed, and one that only lets in apps it chose itself.

use base64::prelude::{BASE64_STANDARD, Engine};
use laravel::http::client::reqwest::Url;
use serde::Serialize;

use crate::models::SignIn;
use crate::services::api::FileIn;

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
    /// What to know about that token before making one.
    pub key_about: Option<&'static str>,
    /// What a key is for, where the server itself doesn't take one. Also the whole of an app that has no server of
    /// its own, and then its address is the app's.
    pub key_api: Option<KeyApi>,
    /// How a key is sent, where that isn't as a plain token.
    #[serde(skip)]
    key_form: KeyForm,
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
    pub key_check: Option<KeyCheck>,
    /// For an app that costs its owner money, the tools that are known not to.
    #[serde(skip)]
    free: Option<&'static [&'static str]>,
    /// Tools that write to others in their owner's name, so they ask until they're always allowed.
    #[serde(skip)]
    asks_first: &'static [&'static str],
    /// Other hosts where the same money can be spent, such as its API. Everything there costs.
    #[serde(skip)]
    costly_hosts: &'static [&'static str],
}

/// A service's own API, for a key that its MCP server doesn't take, or for one without such a server. Its tools come
/// from a description in `services/api/own`, which only has what nanos need.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct KeyApi {
    /// Where it is, and the only place the key goes.
    pub address: &'static str,
    #[serde(skip)]
    pub description: &'static str,
    /// A tool that needs no input and changes nothing, to try a key with. None where people only sign in.
    #[serde(skip)]
    pub check: Option<&'static str>,
    /// Tools that only read, though their method says they could change something.
    #[serde(skip)]
    pub reads: &'static [&'static str],
    /// Tools with a file in them that the description can't tell about.
    #[serde(skip)]
    pub files: &'static [(&'static str, FileIn)],
}

/// How to find out whether a key is right.
#[derive(Clone, Copy, Debug)]
pub struct KeyCheck {
    pub tool: &'static str,
    /// How it starts when it turns a key down in the words of a tool's answer.
    pub refusals: &'static [&'static str],
    /// Whether a key that may not use this tool may use none of them.
    pub speaks_for_all: bool,
}

/// How a service wants its key.
#[derive(Clone, Copy, Debug)]
enum KeyForm {
    /// Sent as `Authorization: Bearer`, like any token.
    Bearer,
    /// With another word before it.
    After(&'static str),
    /// Someone's email, a colon and the key, in Base64.
    Basic,
    /// In a header of its own.
    In(&'static str),
}

const AUTHORIZATION: &str = "authorization";

/// Stands before an app's ID where other APIs have the address of their description.
const OWN: &str = "nanocrew:";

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
            key_about: None,
            key_api: None,
            key_form: KeyForm::Bearer,
            registrar: None,
            also: &[],
            scope: None,
            key_check: None,
            free: None,
            asks_first: &[],
            costly_hosts: &[],
        }
    }

    /// One at Microsoft, where everything is in one API. Each part of it has an address of its own, so they aren't
    /// taken for each other.
    const fn at_microsoft(
        self,
        description: &'static str,
        scope: &'static str,
        files: &'static [(&'static str, FileIn)],
    ) -> Self {
        Self {
            registrar: Some("microsoft"),
            scope: Some(scope),
            key_api: Some(KeyApi {
                address: self.address,
                description,
                check: None,
                reads: &[],
                files,
            }),
            ..self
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

    /// One that works without a token, or that people sign in to, and that takes one as well.
    const fn or_token_from(self, page: &'static str) -> Self {
        Self {
            token_page: Some(page),
            ..self
        }
    }

    const fn key_needs(self, about: &'static str) -> Self {
        Self {
            key_about: Some(about),
            ..self
        }
    }

    const fn key_goes_to(self, api: KeyApi) -> Self {
        Self {
            key_api: Some(api),
            ..self
        }
    }

    const fn key_as(self, key_form: KeyForm) -> Self {
        Self { key_form, ..self }
    }

    const fn checks_key_with(self, tool: &'static str) -> Self {
        Self {
            key_check: Some(KeyCheck {
                tool,
                refusals: &[],
                speaks_for_all: false,
            }),
            ..self
        }
    }

    /// The same, where a key works for all of its tools or for none, and is turned down in these words.
    const fn checks_every_key_with(self, tool: &'static str, refusals: &'static [&'static str]) -> Self {
        Self {
            key_check: Some(KeyCheck {
                tool,
                refusals,
                speaks_for_all: true,
            }),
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

    const fn asks_before(self, asks_first: &'static [&'static str]) -> Self {
        Self { asks_first, ..self }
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

    /// The header that carries a key and the whole of its value, if it isn't a plain token.
    pub fn header(&self, key: &str) -> Option<(&'static str, String)> {
        let (word, value) = match self.key_form {
            KeyForm::Bearer => return None,
            KeyForm::In(name) => return Some((name, key.to_owned())),
            KeyForm::After(word) => (word, key.to_owned()),
            KeyForm::Basic => ("Basic", BASE64_STANDARD.encode(key)),
        };

        // No key has a space in it, so then it's all of a header, maybe for another kind of key...
        let value = if key.contains(' ') {
            key.to_owned()
        } else {
            format!("{word} {value}")
        };

        Some((AUTHORIZATION, value))
    }

    /// Whether it has no MCP server, so what people sign in to is its own API.
    pub fn is_api(&self) -> bool {
        self.key_address() == Some(self.address)
    }

    fn key_address(&self) -> Option<&'static str> {
        self.key_api.map(|api| api.address)
    }

    /// Where the tools of its [`KeyApi`] are described, for a connection to remember.
    pub fn own_description(&self) -> String {
        format!("{OWN}{}", self.id)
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
        "Search, read, sort and send mail. Google may ask you before it sends one.",
        "https://gmailmcp.googleapis.com/mcp/v1",
    )
    .registered_with("google")
    .asks_for(
        "https://www.googleapis.com/auth/gmail.readonly \
         https://www.googleapis.com/auth/gmail.compose \
         https://www.googleapis.com/auth/gmail.modify",
    )
    .also(&["mail", "email", "google mail", "google"]),
    App::new(
        "outlook",
        "Outlook",
        Category::Calendar,
        "Search, read, sort and send mail. Your nanos ask before they send one.",
        "https://graph.microsoft.com/v1.0/me",
    )
    .at_microsoft(
        include_str!("api/own/outlook.yaml"),
        "Mail.ReadWrite Mail.Send offline_access",
        &[("save_attachment", FileIn::Answer)],
    )
    .asks_before(&["send_mail", "reply_to_mail", "reply_to_all", "forward_mail"])
    .also(&["mail", "email", "hotmail", "outlook mail", "office 365", "microsoft 365", "microsoft"]),
    App::new(
        "outlook-calendar",
        "Outlook Calendar",
        Category::Calendar,
        "Look up, plan and change events.",
        "https://graph.microsoft.com/v1.0",
    )
    .at_microsoft(
        include_str!("api/own/outlook-calendar.yaml"),
        "Calendars.ReadWrite offline_access",
        &[],
    )
    .also(&["calendar", "outlook", "office 365", "microsoft 365", "microsoft"]),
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
        "onedrive",
        "OneDrive",
        Category::Files,
        "Find, read, add and share files.",
        "https://graph.microsoft.com/v1.0/me/drive",
    )
    .at_microsoft(
        include_str!("api/own/onedrive.yaml"),
        "Files.ReadWrite offline_access",
        &[("save_file", FileIn::Link), ("upload_file", FileIn::Request)],
    )
    .asks_before(&["share_with_link", "share_with_people"])
    .also(&["one drive", "drive", "office 365", "microsoft 365", "microsoft"]),
    App::new(
        "notion",
        "Notion",
        Category::Files,
        "Search, read and write pages and databases.",
        "https://mcp.notion.com/mcp",
    )
    .or_token_from("https://www.notion.so/developers")
    .key_needs("Make an MCP token there. Notion only has them on its Business and Enterprise plans, for owners of the workspace.")
    .also(&["notes", "wiki"]),
    App::new(
        "airtable",
        "Airtable",
        Category::Files,
        "Read and change records in your bases.",
        "https://mcp.airtable.com/mcp",
    )
    .or_token_from("https://airtable.com/create/tokens")
    .key_needs("Add the scopes for records and for the schema of bases, and pick the bases.")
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
    .or_token_from("https://linear.app/settings/account/security")
    .also(&["issues", "tasks"]),
    App::new(
        "atlassian",
        "Atlassian",
        Category::Projects,
        "Work with Jira issues and Confluence pages.",
        "https://mcp.atlassian.com/v2/mcp",
    )
    .or_token_from("https://id.atlassian.com/manage-profile/security/api-tokens?autofillToken&appId=mcp-v2&selectedScopes=all")
    .key_needs("Enter your email, a colon and the token, as in ada@example.com:token. An admin of your organization has to allow API tokens for Atlassian’s MCP server first.")
    .key_as(KeyForm::Basic)
    .also(&["jira", "confluence", "issues", "wiki"]),
    App::new(
        "asana",
        "Asana",
        Category::Projects,
        "Find, create and change tasks and projects.",
        "https://mcp.asana.com/v2/mcp",
    )
    .registered_with("asana")
    .or_token_from("https://app.asana.com/0/my-apps")
    .key_goes_to(KeyApi {
        address: "https://app.asana.com/api/1.0",
        description: include_str!("api/own/asana.yaml"),
        check: Some("get_me"),
        reads: &[],
        files: &[],
    })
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
    .or_token_from("https://api.slack.com/apps")
    .also(&["messages"]),
    App::new(
        "hubspot",
        "HubSpot",
        Category::Customers,
        "Look up and change contacts, companies and deals.",
        "https://mcp.hubspot.com/",
    )
    .registered_with("hubspot")
    .or_token_from("https://app.hubspot.com")
    .key_goes_to(KeyApi {
        address: "https://api.hubapi.com/",
        description: include_str!("api/own/hubspot.yaml"),
        check: Some("list_owners"),
        reads: &["search_records"],
        files: &[],
    })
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
    .or_token_from("https://dashboard.stripe.com/apikeys")
    .key_needs("Make one for an AI agent there. Stripe stops taking other kinds on January 11, 2027.")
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
    .or_token_from("https://gitlab.com/-/user_settings/personal_access_tokens")
    .key_needs("Make a fine-grained token with the “MCP tool” resource and its “Execute” permission. GitLab takes no other kind here.")
    .also(&["git", "code", "issues"]),
    App::new(
        "sentry",
        "Sentry",
        Category::Development,
        "Look into errors and slow requests.",
        "https://mcp.sentry.dev/mcp",
    )
    .or_token_from("https://sentry.io/settings/account/api/auth-tokens/")
    .key_as(KeyForm::After("Sentry-Bearer"))
    .checks_key_with("whoami")
    .also(&["errors", "crashes"]),
    App::new(
        "supabase",
        "Supabase",
        Category::Development,
        "Manage projects and query their databases.",
        "https://mcp.supabase.com/mcp",
    )
    .or_token_from("https://supabase.com/dashboard/account/tokens")
    .also(&["postgres", "database"]),
    App::new(
        "neon",
        "Neon",
        Category::Development,
        "Manage and query Postgres databases.",
        "https://mcp.neon.tech/mcp",
    )
    .or_token_from("https://console.neon.tech/app/settings/api-keys")
    .also(&["postgres", "database"]),
    App::new(
        "cloudflare",
        "Cloudflare",
        Category::Development,
        "Manage sites, Workers and other parts of your account.",
        "https://mcp.cloudflare.com/mcp",
    )
    .or_token_from("https://dash.cloudflare.com/profile/api-tokens")
    .key_needs("One that only works from certain IP addresses can’t be used.")
    .also(&["dns", "hosting"]),
    App::new(
        "posthog",
        "PostHog",
        Category::Development,
        "Ask about how people use your product.",
        "https://mcp.posthog.com/mcp",
    )
    .or_token_from("https://app.posthog.com/settings/user-api-keys?preset=mcp_server")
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
    .or_token_from("https://cloud.digitalocean.com/account/api/tokens")
    .also(&["hosting", "deploy", "droplets", "servers"]),
    App::new(
        "netlify",
        "Netlify",
        Category::Development,
        "Deploy and manage your sites.",
        "https://mcp.netlify.com/mcp",
    )
    .or_token_from("https://app.netlify.com/user/applications#personal-access-tokens")
    .also(&["hosting", "deploy", "website"]),
    App::new(
        "planetscale",
        "PlanetScale",
        Category::Development,
        "Look into and query your databases.",
        "https://mcp.pscale.dev/mcp/planetscale",
    )
    .or_token_from("https://app.planetscale.com/~/settings/service-tokens")
    .key_needs("Make a service token there, and enter only its secret, which starts with pscale_tkn_.")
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
    .or_token_from("https://www.firecrawl.dev/app/api-keys")
    .key_needs("It works without one. With one it has more tools and goes by your plan there.")
    .checks_key_with("firecrawl_credit_usage")
    .also(&["web search", "scrape", "internet"]),
    App::new(
        "context7",
        "Context7",
        Category::Knowledge,
        "Up-to-date documentation for programming libraries.",
        "https://mcp.context7.com/mcp",
    )
    .open()
    .or_token_from("https://context7.com/dashboard?tab=settings")
    .key_needs("It works without one. With one you can ask more often.")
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
    .or_token_from("https://huggingface.co/settings/tokens")
    .key_needs("It works without one. With one it can also use what’s in your account.")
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
        "google-maps",
        "Google Maps",
        Category::Knowledge,
        "Places, ratings and routes. Free up to a monthly limit.",
        "https://mapstools.googleapis.com/mcp",
    )
    .with_token_from("https://console.cloud.google.com/google/maps-apis/credentials")
    .key_as(KeyForm::In("x-goog-api-key"))
    // Asked for nothing, it only says whether the key is right...
    .checks_every_key_with(
        "resolve_names",
        &["API key not valid.", "API key expired.", "API Key not found."],
    )
    .costs_except(&["resolve_names", "resolve_maps_urls"])
    .also(&["maps", "places", "directions", "routes", "weather"]),
    App::new(
        "mapbox",
        "Mapbox",
        Category::Knowledge,
        "Places and routes. Free up to a monthly limit.",
        "https://mcp.mapbox.com/mcp",
    )
    // The ones it works out by itself, without asking its paid services...
    .costs_except(&[
        "area_tool",
        "bbox_tool",
        "bearing_tool",
        "buffer_tool",
        "centroid_tool",
        "convex_tool",
        "destination_tool",
        "difference_tool",
        "distance_tool",
        "intersect_tool",
        "length_tool",
        "midpoint_tool",
        "nearest_point_on_line_tool",
        "nearest_point_tool",
        "points_within_polygon_tool",
        "simplify_tool",
        "union_tool",
    ])
    .also(&["maps", "places", "directions", "routes"]),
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
        .find(|app| app.address == address || app.read_only == Some(address) || app.key_address() == Some(address))
}

/// The API whose description comes with Nanocrew, if that's what a connection remembers.
pub fn key_api_at(description: &str) -> Option<&'static KeyApi> {
    let id = description.strip_prefix(OWN)?;

    APPS.iter().find(|app| app.id == id)?.key_api.as_ref()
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

/// Whether a tool of a saved server writes to others in its owner's name.
pub fn asks_first(address: &str, tool: &str) -> bool {
    at(address).is_some_and(|app| app.asks_first.contains(&tool))
}

/// The app at an address, if it's one that reaches many services.
pub fn router_at(address: &str) -> Option<&'static App> {
    let host_there = host(address)?;

    APPS.iter()
        .find(|app| app.category == Category::Routers && host(app.address).as_deref() == Some(host_there.as_str()))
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
    use crate::services::api::description;

    #[test]
    fn an_app_goes_by_more_than_its_name() {
        let ids = |text| named(text).iter().map(|app| app.id).collect::<Vec<_>>();

        assert_eq!(ids(" google calendar "), ["google-calendar"]);
        assert_eq!(ids("Jira"), ["atlassian"]);
        assert_eq!(
            ids("calendar"),
            ["google-calendar", "outlook-calendar", "cal-com", "calendly"]
        );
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
    fn looking_something_up_on_a_map_costs_money() {
        for (app, tool) in [
            ("google maps", "search_places"),
            ("google maps", "lookup_weather"),
            ("mapbox", "search_and_geocode_tool"),
            ("mapbox", "directions_tool"),
        ] {
            assert!(is_costly(named(app)[0].address, tool), "{app} {tool}");
        }

        assert!(!is_costly(named("mapbox")[0].address, "distance_tool"));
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
    fn a_key_is_sent_the_way_its_service_wants_it() {
        let header = |app: &str, key| named(app)[0].header(key);
        let sent = |app: &str, key| {
            header(app, key).map(|(name, value)| {
                assert_eq!(name, "authorization");
                value
            })
        };

        assert_eq!(sent("linear", "key"), None);
        assert_eq!(sent("sentry", "key").as_deref(), Some("Sentry-Bearer key"));
        assert_eq!(
            sent("sentry", "Sentry-Bearer key").as_deref(),
            Some("Sentry-Bearer key")
        );
        assert_eq!(
            sent("atlassian", "ada@example.com:key").as_deref(),
            Some("Basic YWRhQGV4YW1wbGUuY29tOmtleQ==")
        );
        assert_eq!(sent("atlassian", "Bearer key").as_deref(), Some("Bearer key"));
        assert_eq!(header("google maps", "key"), Some(("x-goog-api-key", "key".to_owned())));
    }

    #[test]
    fn every_api_for_a_key_has_a_description_that_works() {
        let mut found = 0;

        for app in APPS {
            let Some(api) = app.key_api else {
                continue;
            };
            found += 1;

            let read = description::read(api.description, None).expect(app.id);
            assert_eq!(read.address.as_deref(), Some(api.address.trim_end_matches('/')));
            assert_eq!(read.sign_in, SignIn::Token);
            assert_eq!(read.left_out, 0);
            assert!(read.tools.iter().all(|tool| tool.problem.is_none()), "{}", app.id);

            let tool = |name: &str| read.tools.iter().find(|tool| tool.name == name).expect(name);

            // Only a fresh sign-in needs no check...
            assert_eq!(api.check.is_none(), app.is_api(), "{}", app.id);

            if let Some(check) = api.check {
                assert!(tool(check).read_only && tool(check).input_schema["required"] == serde_json::json!([]));
            }

            for name in api.reads.iter().chain(api.files.iter().map(|(name, _)| name)) {
                tool(name);
            }

            for name in app.asks_first {
                assert!(!tool(name).read_only, "{name}");
            }

            assert_eq!(at(api.address).map(|app| app.id), Some(app.id));
            assert_eq!(
                key_api_at(&app.own_description()).map(|api| api.address),
                Some(api.address)
            );
        }

        assert_eq!(found, 5);
        assert!(key_api_at("https://api.hubapi.com/openapi.json").is_none());
        assert!(key_api_at("nanocrew:linear").is_none());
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
                app.key_check
                    .is_none_or(|check| !app.is_costly(app.address, check.tool)),
                "{}",
                app.id
            );

            for address in [Some(app.address), app.read_only, app.key_address()]
                .into_iter()
                .flatten()
            {
                // Written as it's saved, or `at` wouldn't know it again...
                let saved = Address::parse_exact(address, false).map(|address| address.url);
                assert_eq!(saved.as_deref(), Ok(address));
            }

            if let Some(page) = &app.token_page {
                assert!(page.starts_with("https://"), "{page}");
            }

            // The form has nowhere else to say it...
            assert!(app.token_page.is_some() || (app.key_about.is_none() && (app.key_api.is_none() || app.is_api())));
        }
    }
}
