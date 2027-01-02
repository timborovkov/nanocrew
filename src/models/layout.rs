use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::block::{Card, ChartKind, Series, Tone};

/// An answer that a nano laid out in a chat. It's the nano's own words there, so whatever has a say about those, such
/// as who sees the chat, goes for this too.
#[model]
pub struct Layout {
    pub id: u64,
    pub nano_id: u64,
    /// The run that showed it.
    pub run_id: u64,
    /// The group it was shown in, or None for the nano's own chat.
    pub group_id: Option<u64>,
    pub root: Json<Part>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A picture in a layout, drawn anew when it was shown, so it stays when the file is gone.
#[model]
pub struct LayoutPicture {
    pub id: u64,
    pub layout_id: u64,
    /// What the layout calls it.
    pub number: u32,
    pub media_type: String,
    #[serde(skip)]
    pub image: Vec<u8>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A component with the others in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Part(pub Box<Component<Part>>);

/// What a layout is made of, with the names and the shape of A2UI. It's data that the browser draws with parts of
/// ours, never HTML. `C` is how one names another: by its ID as a nano writes it, and with a `Part` once it's checked.
/// `Layout` in `resources/js/lib/layouts.ts` is the same.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "component", deny_unknown_fields)]
pub enum Component<C> {
    Row {
        children: Vec<C>,
    },
    Column {
        children: Vec<C>,
    },
    List {
        children: Vec<C>,
    },
    Card {
        child: C,
    },
    Tabs {
        tabs: Vec<Tab<C>>,
    },
    Text {
        text: String,
        variant: Option<Variant>,
    },
    Image {
        /// Where it was on the nano's computer.
        path: String,
        description: String,
        /// The `LayoutPicture`, or None if there was none to be had. Only `actions::layouts` says so.
        picture: Option<u32>,
    },
    Icon {
        name: Icon,
    },
    Badge {
        text: String,
        tone: Option<Tone>,
    },
    Link {
        text: String,
        url: String,
    },
    Table {
        title: Option<String>,
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Chart {
        title: Option<String>,
        chart: ChartKind,
        unit: Option<String>,
        labels: Vec<String>,
        series: Vec<Series>,
    },
    Figures {
        title: Option<String>,
        figures: Vec<Card>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tab<C> {
    pub title: String,
    pub child: C,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Variant {
    Heading,
    Body,
    Caption,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Icon {
    Calendar,
    Check,
    Clock,
    Info,
    Location,
    Mail,
    Money,
    Phone,
    Star,
    Warning,
}

impl<C> Component<C> {
    /// The same one with what `each` makes of those in it, or nothing if one of them came to nothing.
    pub fn with<D>(self, mut each: impl FnMut(C) -> Option<D>) -> Option<Component<D>> {
        Some(match self {
            Self::Row { children } => Component::Row {
                children: all(children, each)?,
            },
            Self::Column { children } => Component::Column {
                children: all(children, each)?,
            },
            Self::List { children } => Component::List {
                children: all(children, each)?,
            },
            Self::Card { child } => Component::Card { child: each(child)? },
            Self::Tabs { tabs } => Component::Tabs {
                tabs: all(tabs, |Tab { title, child }| {
                    Some(Tab {
                        title,
                        child: each(child)?,
                    })
                })?,
            },
            Self::Text { text, variant } => Component::Text { text, variant },
            Self::Image {
                path,
                description,
                picture,
            } => Component::Image {
                path,
                description,
                picture,
            },
            Self::Icon { name } => Component::Icon { name },
            Self::Badge { text, tone } => Component::Badge { text, tone },
            Self::Link { text, url } => Component::Link { text, url },
            Self::Table { title, columns, rows } => Component::Table { title, columns, rows },
            Self::Chart {
                title,
                chart,
                unit,
                labels,
                series,
            } => Component::Chart {
                title,
                chart,
                unit,
                labels,
                series,
            },
            Self::Figures { title, figures } => Component::Figures { title, figures },
        })
    }
}

/// Goes on after one that came to nothing, so that all there is to fix is found.
fn all<C, D>(parts: Vec<C>, each: impl FnMut(C) -> Option<D>) -> Option<Vec<D>> {
    parts.into_iter().map(each).collect::<Vec<_>>().into_iter().collect()
}

impl Part {
    /// Do something with each picture in it, in the order they're shown.
    pub fn each_picture(&mut self, see: &mut dyn FnMut(&str, &mut Option<u32>)) {
        match &mut *self.0 {
            Component::Row { children } | Component::Column { children } | Component::List { children } => {
                for child in children {
                    child.each_picture(see);
                }
            }
            Component::Card { child } => child.each_picture(see),
            Component::Tabs { tabs } => {
                for tab in tabs {
                    tab.child.each_picture(see);
                }
            }
            Component::Image { path, picture, .. } => see(path, picture),
            _ => {}
        }
    }
}
