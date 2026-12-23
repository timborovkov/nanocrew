use laravel::prelude::*;
use laravel::{ai, db};
use serde::{Deserialize, Serialize};

use super::list_block::{BreakdownPart, RecordsPart, TotalsPart};

const MAX_TEXT: usize = 20_000;
const MAX_LINE: usize = 300;
const MAX_CELL: usize = 1_000;
const MAX_COLUMNS: usize = 20;
const MAX_ROWS: usize = 500;
const MAX_LABELS: usize = 200;
const MAX_SERIES: usize = 6;
const MAX_PARTS: usize = 6;
const MAX_CARDS: usize = 24;

/// Past this, a number loses digits on its way through JavaScript.
const MAX_VALUE: f64 = 9_007_199_254_740_991.0;

/// One part of a page. It's data that the browser draws, never HTML, so nothing a nano writes here can
/// run or load anything.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, db::Json)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Block {
    Text {
        text: String,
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
    Cards {
        title: Option<String>,
        cards: Vec<Card>,
    },
    Picture {
        /// The key of a `PagePicture` of the same page.
        picture: String,
        width: u32,
        height: u32,
        alt: String,
        caption: Option<String>,
    },
    /// These three show a list. The page only names it, and `actions::page_lists` reads what's in it.
    Records {
        title: Option<String>,
        #[serde(flatten)]
        part: RecordsPart,
    },
    Totals {
        title: Option<String>,
        #[serde(flatten)]
        part: TotalsPart,
    },
    Breakdown {
        title: Option<String>,
        #[serde(flatten)]
        part: BreakdownPart,
    },
    /// What someone with the link gets in place of a list. It's never saved.
    Private,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum ChartKind {
    /// Compares amounts. The values start at zero.
    #[default]
    Bar,
    /// Shows how something changes over time.
    Line,
    /// Shows the parts of one whole, with one series of up to 6 values.
    Share,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ai::Schema)]
pub struct Series {
    /// What the numbers are.
    pub name: String,
    /// One number for each label, in the same order. Null where there is none.
    pub values: Vec<Option<f64>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ai::Schema)]
pub struct Card {
    /// What it's about, such as Sales or Website.
    pub label: String,
    /// The figure or the state, in a few words, such as $12,400 or Working.
    pub value: String,
    /// One more line, such as what changed.
    pub note: Option<String>,
    /// Only when it means something.
    pub tone: Option<Tone>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    Good,
    Warning,
    Bad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    /// `text`, in Markdown. Use ## for headings. HTML and pictures in it aren't drawn.
    Text,
    /// `columns` and `rows`, with an optional `title`.
    Table,
    /// `chart`, `labels` and `series`, with an optional `title` and `unit`.
    Chart,
    /// `cards` side by side, for headline figures or a status board, with an optional `title`.
    Cards,
    /// A picture from `path`, `screenshot` or `picture`, with `alt` and an optional `caption`.
    Picture,
    /// `records`: a list people work with on the page, with an optional `title`. The page draws the forms,
    /// the search and the buttons, and everyone sees a change at once. Make the list first, with make_list.
    Records,
    /// `totals`: figures from a list that stay right by themselves, with an optional `title`.
    Totals,
    /// `breakdown`: a chart of a list that stays right by itself, with an optional `title`.
    Breakdown,
}

/// A part of a page as a nano writes it. Fill in only what its kind needs.
#[derive(Clone, Debug, Serialize, Deserialize, ai::Schema)]
pub struct NewBlock {
    pub kind: BlockKind,
    pub text: Option<String>,
    /// A few words above a table, a chart or cards.
    pub title: Option<String>,
    pub columns: Option<Vec<String>>,
    /// The cells of each row, as many as there are columns.
    pub rows: Option<Vec<Vec<String>>>,
    pub chart: Option<ChartKind>,
    /// What the numbers count, such as $, % or orders.
    pub unit: Option<String>,
    /// What each value belongs to, such as months.
    pub labels: Option<Vec<String>>,
    pub series: Option<Vec<Series>>,
    pub cards: Option<Vec<Card>>,
    /// Where the picture is on your computer. Files from the chat are there too.
    pub path: Option<String>,
    /// The number of a screenshot you took.
    pub screenshot: Option<u64>,
    /// A picture that's on this page already, by what look_at_page calls it.
    pub picture: Option<String>,
    /// What the picture shows, for someone who can't see it.
    pub alt: Option<String>,
    pub caption: Option<String>,
    pub records: Option<RecordsPart>,
    pub totals: Option<TotalsPart>,
    pub breakdown: Option<BreakdownPart>,
}

/// Where a nano wants a picture from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PictureSource {
    Workspace(String),
    Screenshot(u64),
    /// It's on the page already.
    Kept(String),
}

/// A block that was checked. A picture still has to be drawn.
#[derive(Debug, PartialEq)]
pub enum Checked {
    Ready(Block),
    Picture {
        source: PictureSource,
        alt: String,
        caption: Option<String>,
    },
}

impl NewBlock {
    pub fn is_picture(&self) -> bool {
        self.kind == BlockKind::Picture
    }

    /// The lists it names, whatever kind it says it is.
    pub fn lists(&self) -> impl Iterator<Item = u64> {
        let records = self.records.as_ref().map(|part| part.list);
        let totals = self.totals.as_ref().map(|part| part.list);
        let breakdown = self.breakdown.as_ref().map(|part| part.list);

        records.into_iter().chain(totals).chain(breakdown)
    }

    /// Check what a nano wrote, or say what to fix.
    pub fn check(self) -> Result<Checked, String> {
        let title = optional(self.title, "title", MAX_LINE)?;

        Ok(Checked::Ready(match self.kind {
            BlockKind::Text => Block::Text {
                text: text(self.text.unwrap_or_default(), "text", MAX_TEXT)?,
            },
            BlockKind::Table => {
                let columns = lines(self.columns, "columns", MAX_COLUMNS, MAX_LINE)?;
                let rows = self.rows.unwrap_or_default();

                at_most(rows.len(), "rows", MAX_ROWS)?;

                for (index, row) in rows.iter().enumerate() {
                    if row.len() != columns.len() {
                        return Err(format!(
                            "Row {} has {} cells, but there are {} columns.",
                            index + 1,
                            row.len(),
                            columns.len()
                        ));
                    }

                    for cell in row {
                        fits(cell, "cell", MAX_CELL)?;
                    }
                }

                Block::Table { title, columns, rows }
            }
            BlockKind::Chart => {
                let chart = self.chart.ok_or("Say which `chart` it is.")?;
                let labels = lines(self.labels, "labels", MAX_LABELS, MAX_LINE)?;
                let series = self.series.unwrap_or_default();

                check_series(chart, labels.len(), &series)?;

                Block::Chart {
                    title,
                    chart,
                    unit: optional(self.unit, "unit", 20)?,
                    labels,
                    series,
                }
            }
            BlockKind::Cards => {
                let cards = self.cards.unwrap_or_default();

                if cards.is_empty() {
                    return Err("The `cards` are missing.".to_owned());
                }

                at_most(cards.len(), "cards", MAX_CARDS)?;

                for card in &cards {
                    fits(&card.label, "label", MAX_LINE)?;
                    fits(&card.value, "value", MAX_LINE)?;
                    fits(card.note.as_deref().unwrap_or_default(), "note", MAX_LINE)?;
                }

                Block::Cards { title, cards }
            }
            // Whether there is such a list is for `actions::page_lists` to say...
            BlockKind::Records => {
                let part = self.records.ok_or("The `records` are missing.")?;
                part.check()?;

                Block::Records { title, part }
            }
            BlockKind::Totals => {
                let part = self.totals.ok_or("The `totals` are missing.")?;
                part.check()?;

                Block::Totals { title, part }
            }
            BlockKind::Breakdown => {
                let part = self.breakdown.ok_or("The `breakdown` is missing.")?;
                part.check()?;

                Block::Breakdown { title, part }
            }
            BlockKind::Picture => {
                return Ok(Checked::Picture {
                    source: match (self.path, self.screenshot, self.picture) {
                        (Some(path), None, None) => PictureSource::Workspace(path),
                        (None, Some(id), None) => PictureSource::Screenshot(id),
                        (None, None, Some(key)) => PictureSource::Kept(key),
                        _ => return Err("Give one of `path`, `screenshot` and `picture`.".to_owned()),
                    },
                    alt: text(self.alt.unwrap_or_default(), "alt", MAX_CELL)?,
                    caption: optional(self.caption, "caption", MAX_CELL)?,
                });
            }
        }))
    }
}

impl Block {
    pub fn picture(&self) -> Option<&str> {
        match self {
            Self::Picture { picture, .. } => Some(picture),
            _ => None,
        }
    }

    /// The list this shows, if it shows one.
    pub fn list(&self) -> Option<u64> {
        match self {
            Self::Records { part, .. } => Some(part.list),
            Self::Totals { part, .. } => Some(part.list),
            Self::Breakdown { part, .. } => Some(part.list),
            _ => None,
        }
    }

    /// The start of a page, small enough to send along with a chat. Doing it again changes nothing.
    pub fn preview(blocks: &[Self]) -> Vec<Self> {
        blocks.iter().take(4).map(Self::shortened).collect()
    }

    fn shortened(&self) -> Self {
        let mut block = self.clone();

        match &mut block {
            Self::Text { text } => *text = text.chars().take(400).collect(),
            Self::Table { title, columns, rows } => {
                cut_all(title);
                columns.truncate(6);
                rows.truncate(4);
                cut_all(columns);

                for row in rows {
                    row.truncate(6);
                    cut_all(row);
                }
            }
            Self::Cards { title, cards } => {
                cut_all(title);
                cards.truncate(6);

                for card in cards {
                    cut(&mut card.label);
                    cut(&mut card.value);
                    cut_all(&mut card.note);
                }
            }
            Self::Chart {
                title, labels, series, ..
            } => {
                cut_all(title);
                labels.truncate(24);
                cut_all(labels);

                for series in series {
                    cut(&mut series.name);
                    series.values.truncate(24);
                }
            }
            Self::Picture { alt, caption, .. } => {
                cut(alt);
                cut_all(caption);
            }
            Self::Records { title, .. } | Self::Totals { title, .. } | Self::Breakdown { title, .. } => {
                cut_all(title);
            }
            Self::Private => {}
        }

        block
    }
}

fn cut_all<'a>(lines: impl IntoIterator<Item = &'a mut String>) {
    lines.into_iter().for_each(cut);
}

/// Keep the start of a line that's too long for a preview.
fn cut(line: &mut String) {
    if let Some((end, _)) = line.char_indices().nth(80) {
        line.truncate(end);
        line.push('…');
    }
}

fn check_series(chart: ChartKind, labels: usize, series: &[Series]) -> Result<(), String> {
    if series.is_empty() {
        return Err("The `series` are missing.".to_owned());
    }

    at_most(series.len(), "series", MAX_SERIES)?;

    for Series { name, values } in series {
        fits(name, "name", MAX_LINE)?;

        if values.len() != labels {
            return Err(format!(
                "A series has {} values, but there are {labels} labels.",
                values.len()
            ));
        }

        if values.iter().flatten().any(|value| value.abs() > MAX_VALUE) {
            return Err("A value is too large to draw.".to_owned());
        }
    }

    if chart != ChartKind::Share {
        return Ok(());
    }

    let values = &series[0].values;
    let is_whole = values.iter().all(|value| value.is_some_and(|value| value >= 0.0));

    if series.len() > 1 || values.len() > MAX_PARTS || !is_whole || values.iter().flatten().sum::<f64>() <= 0.0 {
        return Err(format!(
            "A share chart takes one series of up to {MAX_PARTS} values, none of them below zero."
        ));
    }

    Ok(())
}

fn lines(found: Option<Vec<String>>, name: &str, most: usize, longest: usize) -> Result<Vec<String>, String> {
    let found = found.unwrap_or_default();

    if found.is_empty() {
        return Err(format!("The `{name}` are missing."));
    }

    at_most(found.len(), name, most)?;

    for line in &found {
        fits(line, name, longest)?;
    }

    Ok(found)
}

fn optional(found: Option<String>, name: &str, longest: usize) -> Result<Option<String>, String> {
    match found {
        Some(found) if !found.trim().is_empty() => text(found, name, longest).map(Some),
        _ => Ok(None),
    }
}

fn text(found: String, name: &str, longest: usize) -> Result<String, String> {
    if found.trim().is_empty() {
        return Err(format!("The `{name}` is missing."));
    }

    fits(&found, name, longest)?;

    Ok(found)
}

fn fits(found: &str, name: &str, longest: usize) -> Result<(), String> {
    if found.chars().count() > longest {
        return Err(format!("A `{name}` is longer than {longest} characters."));
    }

    Ok(())
}

fn at_most(count: usize, name: &str, most: usize) -> Result<(), String> {
    if count > most {
        return Err(format!("There are {count} `{name}`, and {most} is the most."));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn check(block: Value) -> Result<Checked, String> {
        serde_json::from_value::<NewBlock>(block).expect("a block").check()
    }

    #[test]
    fn a_block_needs_what_its_kind_shows() {
        for (block, reason) in [
            (json!({ "kind": "text", "text": "  " }), "`text` is missing"),
            (json!({ "kind": "table", "rows": [["a"]] }), "`columns` are missing"),
            (
                json!({ "kind": "table", "columns": ["a", "b"], "rows": [["1", "2"], ["1"]] }),
                "Row 2 has 1 cells",
            ),
            (json!({ "kind": "cards" }), "`cards` are missing"),
            (json!({ "kind": "chart", "labels": ["a"] }), "which `chart`"),
            (
                json!({ "kind": "chart", "chart": "bar", "labels": ["a", "b"], "series": [{ "name": "n", "values": [1] }] }),
                "1 values, but there are 2 labels",
            ),
            (
                json!({ "kind": "chart", "chart": "share", "labels": ["a", "b"], "series": [{ "name": "n", "values": [1, -1] }] }),
                "none of them below zero",
            ),
            (
                json!({ "kind": "chart", "chart": "line", "labels": ["a"], "series": [{ "name": "n", "values": [1e300] }] }),
                "too large",
            ),
            (json!({ "kind": "picture", "alt": "A cake" }), "Give one of"),
            (
                json!({ "kind": "picture", "alt": "A cake", "path": "a.png", "screenshot": 1 }),
                "Give one of",
            ),
            (json!({ "kind": "picture", "path": "a.png" }), "`alt` is missing"),
            (
                json!({ "kind": "text", "text": "a".repeat(MAX_TEXT + 1) }),
                "longer than",
            ),
        ] {
            let refused = check(block.clone()).expect_err("it can't be drawn");

            assert!(refused.contains(reason), "{block}: {refused}");
        }
    }

    #[test]
    fn a_picture_only_comes_from_places_the_nano_already_has() {
        // An address isn't one of the ways to ask, so a page can't fetch anything by itself...
        assert!(check(json!({ "kind": "picture", "alt": "A", "address": "https://a.test/a.png" })).is_err());
        assert_eq!(
            check(json!({ "kind": "picture", "alt": "A", "path": "a.png", "caption": " " })),
            Ok(Checked::Picture {
                source: PictureSource::Workspace("a.png".to_owned()),
                alt: "A".to_owned(),
                caption: None,
            })
        );
    }
}
