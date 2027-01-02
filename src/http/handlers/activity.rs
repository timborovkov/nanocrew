use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::time::civil::Date;
use serde_json::json;

use crate::actions::audit;
use crate::actions::audit::reading::{Filter, Line, Reader, View};
use crate::actions::devices::Login;
use crate::models::{Area, Decision, Did, InstallPolicy, KeptFor, User};
use crate::services::csv::{self, Cell};

/// Which entries to show. Everything left out shows all.
#[laravel::query]
pub struct Shown {
    #[default]
    pub view: View,
    pub area: Option<Area>,
    pub nano: Option<u64>,
    pub person: Option<u64>,
    pub decision: Option<Decision>,
    pub from: Option<Date>,
    pub to: Option<Date>,
    /// Only those before this one.
    pub before: Option<u64>,
}

impl Shown {
    fn filter(&self) -> Filter {
        Filter {
            area: self.area,
            nano_id: self.nano,
            user_id: self.person,
            decision: self.decision,
            from: self.from,
            to: self.to,
        }
    }
}

pub async fn index(Authenticated(user): Authenticated<User>, Query(shown): Query<Shown>) -> laravel::Result<Page> {
    // They may have gone to a space that isn't theirs, with this page open...
    let reader = match Reader::of(&user, shown.view).await? {
        Some(reader) => reader,
        None => Reader::of(&user, View::Mine)
            .await?
            .ok_or_else(|| laravel::abort(404))?,
    };
    let (lines, has_more) = reader.page(&shown.filter(), shown.before).await?;
    let areas: Vec<_> = Area::ALL
        .iter()
        .filter(|area| reader.can_hold(**area))
        .map(|area| json!({ "value": area, "label": area.label() }))
        .collect();
    let decisions: Vec<_> = Decision::ALL
        .iter()
        .map(|decision| json!({ "value": decision, "label": decision.label() }))
        .collect();

    Ok(inertia::render(
        "Settings/Activity",
        props! {
            log => json!({
                "view": reader.view(),
                "views": reader.views(),
                "entries": lines,
                "has_more": has_more,
                "before": shown.before,
                "filter": {
                    "area": shown.area,
                    "nano": shown.nano,
                    "person": shown.person,
                    "decision": shown.decision,
                    "from": shown.from,
                    "to": shown.to,
                },
                "people": reader.people().await?,
                "nanos": reader.nanos().await?,
            }),
            areas => areas,
            decisions => decisions,
            keptFor => audit::kept_for().await?,
        },
    ))
}

/// The same entries as a file, all at once.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    Query(shown): Query<Shown>,
) -> laravel::Result<impl IntoResponse> {
    let reader = Reader::of(&user, shown.view)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let lines = reader.all(&shown.filter()).await?;
    let entry = match shown.view {
        View::Mine => audit::by(&user, Did::LogDownloaded).detail("their own"),
        View::Space => audit::by(&user, Did::LogDownloaded)
            .in_space(reader.space_id)
            .detail("the space’s"),
        View::Install => audit::by(&user, Did::InstallLogDownloaded),
    };
    entry.save().await?;

    Ok(Download::new("activity.csv", file(&lines)).with_header("x-content-type-options", "nosniff"))
}

fn file(lines: &[Line]) -> String {
    let words = |text: &str| Cell::Text(text.to_owned());
    let head = [
        "When",
        "Who",
        "For",
        "Kind",
        "What",
        "About",
        "Site",
        "Detail",
        "Who allowed it",
    ];
    let mut rows = vec![head.map(words).into()];

    rows.extend(lines.iter().map(|line| {
        vec![
            Cell::Plain(line.at.to_string()),
            words(&line.who),
            words(line.for_whom.as_deref().unwrap_or_default()),
            words(line.area),
            words(&line.text),
            words(&line.things.join(", ")),
            words(line.site.as_deref().unwrap_or_default()),
            words(line.detail.as_deref().unwrap_or_default()),
            words(line.decision.unwrap_or_default()),
        ]
    }));

    csv::write(&rows)
}

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct Keeping {
    pub kept_for: KeptFor,
}

/// How long everyone's entries are kept here.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<Keeping>,
) -> laravel::Result<Redirect> {
    Login::of(&session)
        .transaction(async || {
            audit::keep_for(input.kept_for).await?;

            audit::by(&user, Did::KeptForChanged)
                .detail(input.kept_for.label())
                .save()
                .await
        })
        .await?;

    Ok(Redirect::back())
}
