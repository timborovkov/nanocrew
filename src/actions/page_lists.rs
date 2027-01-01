//! What a page does with lists. A page names a list, its fields and what people may do there, once, when
//! its nano saves it. Whoever opens the page only says which part of it they use, so everything they read
//! or change is checked here, against the page as it is now.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use laravel::time::civil::{Date, Weekday};
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::lists::{self, Titles, Values};
use crate::models::{
    Block, BreakdownPart, Can, ChartKind, Field, FieldKind, List, Measure, Nano, Page, PageRevision, Period, Record,
    RecordsPart, RecordsView, Series, TotalsPart, User,
};

/// How many records a part of a page shows at first, and at most.
const SHOWN: usize = 100;
const MAX_SHOWN: usize = 1_000;

/// How many records someone can pick from for a link. The newest ones.
const MAX_OPTIONS: u64 = 500;

/// What a chart has room for.
const MAX_BARS: usize = 24;
const MAX_SHARES: usize = 6;

/// Find the list a block names, and put the ids of its fields in place of what the nano calls them, so the
/// page goes on working when one gets another name.
pub async fn bind(space_id: u64, block: Block) -> laravel::Result<Result<Block, String>> {
    let Some(id) = block.list() else {
        return Ok(Ok(block));
    };

    Ok(match lists::find(space_id, id).await? {
        Some(list) => bound(&list, block),
        None => Err(format!(
            "There's no list {id}. Look with list_lists, or make one first."
        )),
    })
}

fn bound(list: &List, mut block: Block) -> Result<Block, String> {
    let find = |name: &str| {
        list.named(name)
            .ok_or_else(|| format!("“{}” has no field “{name}”.", list.name))
    };
    let known = |name: &mut String| {
        name.clone_from(&find(name)?.id);

        Ok::<_, String>(())
    };
    let countable = |name: &mut Option<String>| match name {
        Some(name) if find(name)?.is_countable() => known(name),
        Some(name) => Err(format!("“{name}” is no number or money, so it doesn't add up.")),
        None => Ok(()),
    };
    let dated = |name: &mut Option<String>| match name {
        Some(name) if find(name)?.kind == FieldKind::Date => known(name),
        Some(name) => Err(format!("“{name}” is no date.")),
        None => Ok(()),
    };

    match &mut block {
        Block::Records { part, .. } => {
            part.fields.iter_mut().try_for_each(known)?;

            if let Some(group_by) = &mut part.group_by {
                if find(group_by)?.kind != FieldKind::Choice {
                    return Err(format!("“{group_by}” is no choice, so it has no columns."));
                }

                known(group_by)?;
                // Moving a card changes it, so it's one of the fields...
                part.fields.push(group_by.clone());
            }

            if let Some(sort_by) = &mut part.sort_by {
                known(sort_by)?;
            }

            let mut met = Vec::new();
            part.fields.retain(|id| {
                let is_new = !met.contains(id);
                met.push(id.clone());

                is_new
            });

            let title = list.title().filter(|title| !part.fields.contains(&title.id));

            if let Some(title) = title.filter(|_| part.can.contains(&Can::Add)) {
                return Err(format!(
                    "Nobody can add a record without “{}”, so put it in `fields`.",
                    title.name
                ));
            }
        }
        Block::Totals { part, .. } => {
            for total in &mut part.totals {
                countable(&mut total.field)?;
                dated(&mut total.date_field)?;
            }
        }
        Block::Breakdown { part, .. } => {
            known(&mut part.by)?;
            countable(&mut part.field)?;
            dated(&mut part.date_field)?;
        }
        _ => {}
    }

    Ok(block)
}

/// What someone is looking for in one part of a page.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Look {
    find: String,
    most: Option<usize>,
}

/// By the number of the block, counted from zero.
pub type Looks = HashMap<usize, Look>;

/// Read it from the page's address, where anyone can write anything.
pub fn read_looks(text: Option<&str>) -> Looks {
    text.and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default()
}

/// One part of a page that shows a list, with what's in it right now.
#[derive(Debug, Serialize)]
pub struct View {
    block: usize,
    /// Nothing if it was deleted.
    list: Option<ShownList>,
    /// Every list it reads, with the ones that links lead to. It's the same until one of these changes.
    reads: Vec<u64>,
    fields: Vec<ShownField>,
    can: Vec<Can>,
    records: Vec<ShownRecord>,
    /// How many match, on screen or not.
    found: usize,
    /// How many there are.
    total: usize,
    totals: Vec<Figure>,
    breakdown: Option<Chart>,
}

#[derive(Debug, Serialize)]
pub struct ShownList {
    id: u64,
    name: String,
}

#[derive(Debug, Serialize)]
pub struct ShownField {
    id: String,
    name: String,
    kind: FieldKind,
    choices: Vec<String>,
    currency: Option<String>,
    /// For a link: the list it leads to, and what the records on screen are linked to. What else can be
    /// picked comes when a form opens, see `options`.
    list: Option<u64>,
    options: Vec<Pick>,
}

#[derive(Debug, Serialize)]
pub struct Pick {
    id: u64,
    title: String,
}

#[derive(Debug, Serialize)]
pub struct ShownRecord {
    id: u64,
    version: u32,
    title: String,
    /// The way someone would type them.
    values: BTreeMap<String, String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Figure {
    label: String,
    /// Nothing if there's nothing to take the average of.
    value: Option<f64>,
    currency: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Chart {
    chart: ChartKind,
    labels: Vec<String>,
    series: Vec<Series>,
    currency: Option<String>,
    /// Whether the labels are months, such as 2026-03.
    months: bool,
}

/// A list with everything in it, read once for a page.
struct Loaded {
    list: List,
    records: Vec<Record>,
}

/// The fields of a block that say something about another list's records.
fn links<'a>(list: &'a List, block: &Block) -> Vec<&'a Field> {
    let ids = match block {
        Block::Records { part, .. } => part.fields.as_slice(),
        Block::Breakdown { part, .. } => std::slice::from_ref(&part.by),
        _ => &[],
    };

    ids.iter()
        .filter_map(|id| list.field(id))
        .filter(|field| field.list.is_some())
        .collect()
}

fn reads(id: u64, links: &[&Field]) -> Vec<u64> {
    let mut reads = vec![id];

    for id in links.iter().filter_map(|field| field.list) {
        if !reads.contains(&id) {
            reads.push(id);
        }
    }

    reads
}

/// Every part of a version that shows a list, as this person sees it. An older version is only to look at.
/// With `touched`, only the parts that read one of those lists.
pub async fn views(
    page: &Page,
    shown: &PageRevision,
    user: &User,
    looks: &Looks,
    touched: Option<&[u64]>,
) -> laravel::Result<Vec<View>> {
    let space_id = Nano::find_or_fail(page.nano_id).await?.space_id;
    let is_newest = shown.number == page.revision;
    let today = laravel::now().with_time_zone(user.zone()).date();
    let mut loaded: HashMap<u64, Loaded> = HashMap::new();
    let mut titles = Titles::new();
    let mut parts = Vec::new();

    if shown.blocks.0.iter().all(|block| block.list().is_none()) {
        return Ok(Vec::new());
    }

    let mut lists: HashMap<u64, List> = lists::of(space_id)
        .await?
        .into_iter()
        .map(|list| (list.id, list))
        .collect();

    for (index, block) in shown.blocks.0.iter().enumerate() {
        let Some(id) = block.list() else { continue };
        let reads = lists
            .get(&id)
            .map_or_else(|| vec![id], |list| reads(id, &links(list, block)));

        if touched.is_none_or(|touched| reads.iter().any(|id| touched.contains(id))) {
            parts.push((index, id, block, reads));
        }
    }

    // Each list once, however many parts show it or lead to it...
    let own: HashSet<u64> = parts.iter().map(|(_, id, ..)| *id).collect();
    // A list can also lead to itself...
    let linked: HashSet<u64> = parts
        .iter()
        .filter_map(|(_, id, block, _)| Some(links(lists.get(id)?, block)))
        .flatten()
        .filter_map(|field| field.list)
        .collect();

    for id in own.union(&linked) {
        let Some(list) = lists.remove(id) else { continue };

        if !own.contains(id) {
            titles.insert(*id, lists::titles_in(&list).await?);

            continue;
        }

        let records = lists::records(&list).await?;

        if linked.contains(id) {
            titles.insert(*id, lists::titles(&list, &records));
        }

        loaded.insert(*id, Loaded { list, records });
    }

    Ok(parts
        .into_iter()
        .map(|(index, id, block, reads)| {
            let mut view = View::new(index, reads);

            if let Some(loaded) = loaded.get(&id) {
                view.show(&loaded.list);

                match block {
                    Block::Records { part, .. } => {
                        if is_newest {
                            view.can.clone_from(&part.can);
                        }

                        let default = Look::default();
                        show_records(&mut view, loaded, part, looks.get(&index).unwrap_or(&default), &titles);
                    }
                    Block::Totals { part, .. } => view.totals = figures(loaded, part, today),
                    Block::Breakdown { part, .. } => view.breakdown = breakdown(loaded, part, &titles, today),
                    _ => {}
                }
            }

            view
        })
        .collect())
}

impl View {
    fn new(block: usize, reads: Vec<u64>) -> Self {
        Self {
            block,
            list: None,
            reads,
            fields: Vec::new(),
            can: Vec::new(),
            records: Vec::new(),
            found: 0,
            total: 0,
            totals: Vec::new(),
            breakdown: None,
        }
    }

    fn show(&mut self, list: &List) {
        self.list = Some(ShownList {
            id: list.id,
            name: list.name.clone(),
        });
    }
}

/// The whole list, the way a page would show it. For its own page.
pub async fn whole(list: List, look: &Look) -> laravel::Result<View> {
    let part = RecordsPart {
        list: list.id,
        fields: list.fields.0.iter().map(|field| field.id.clone()).collect(),
        can: Vec::new(),
        view: RecordsView::Table,
        group_by: None,
        sort_by: None,
        descending: None,
    };
    let titles = lists::linked_titles(list.space_id, list.fields.0.iter()).await?;
    let linked: Vec<&Field> = list.fields.0.iter().collect();
    let mut view = View::new(0, reads(list.id, &linked));
    view.show(&list);

    let loaded = Loaded {
        records: lists::records(&list).await?,
        list,
    };
    show_records(&mut view, &loaded, &part, look, &titles);

    Ok(view)
}

/// What can be picked for the links in a page's forms, by list. Only once a form is open, because it's a
/// lot to send along each time.
pub async fn options(page: &Page) -> laravel::Result<HashMap<u64, Vec<Pick>>> {
    let space_id = Nano::find_or_fail(page.nano_id).await?.space_id;
    let latest = super::pages::latest(page).await?;
    let mut lists: HashMap<u64, List> = lists::of(space_id)
        .await?
        .into_iter()
        .map(|list| (list.id, list))
        .collect();
    let linked: HashSet<u64> = latest
        .blocks
        .0
        .iter()
        .filter(|block| {
            matches!(block, Block::Records { part, .. }
                if part.can.contains(&Can::Add) || part.can.contains(&Can::Change))
        })
        .filter_map(|block| Some((lists.get(&block.list()?)?, block)))
        .flat_map(|(list, block)| links(list, block))
        .filter_map(|field| field.list)
        .collect();
    let mut options = HashMap::new();

    for id in linked {
        let Some(list) = lists.remove(&id) else { continue };
        let mut picks: Vec<Pick> = lists::newest(&list, MAX_OPTIONS)
            .await?
            .iter()
            .map(|record| Pick {
                id: record.id,
                title: record.title(&list),
            })
            .collect();
        picks.sort_by_cached_key(|pick| pick.title.to_lowercase());

        options.insert(id, picks);
    }

    Ok(options)
}

fn show_records(view: &mut View, loaded: &Loaded, part: &RecordsPart, look: &Look, titles: &Titles) {
    let Loaded { list, records } = loaded;
    // One that was taken away since the page was made isn't there any more...
    let fields: Vec<&Field> = part.fields.iter().filter_map(|id| list.field(id)).collect();

    let shown = if part.view == RecordsView::Form {
        Vec::new()
    } else {
        let mut found = matching(records, &fields, titles, &look.find);

        if let Some(field) = part.sort_by.as_deref().and_then(|id| list.field(id)) {
            sort(&mut found, field, titles, part.descending.unwrap_or_default());
        }

        view.total = records.len();
        view.found = found.len();
        found.truncate(look.most.unwrap_or(SHOWN).clamp(1, MAX_SHOWN));

        found
    };

    view.fields = fields
        .iter()
        .map(|field| ShownField {
            id: field.id.clone(),
            name: field.name.clone(),
            kind: field.kind,
            choices: field.choices.clone(),
            currency: field.currency.clone(),
            list: field.list,
            options: linked(field, titles, &shown),
        })
        .collect();
    view.records = shown
        .into_iter()
        .map(|record| ShownRecord {
            id: record.id,
            version: record.version,
            // Its name may not be one of the fields this page may show...
            title: list
                .title()
                .filter(|title| part.fields.contains(&title.id))
                .map_or_else(String::new, |title| record.text(title)),
            values: fields
                .iter()
                .map(|field| (field.id.clone(), record.text(field)))
                .filter(|(_, text)| !text.is_empty())
                .collect(),
        })
        .collect();
}

/// The records that have every word of a search in what's shown of them.
pub fn matching<'a>(records: &'a [Record], fields: &[&Field], titles: &Titles, find: &str) -> Vec<&'a Record> {
    let find = find.to_lowercase();
    let words: Vec<&str> = find.split_whitespace().collect();

    records
        .iter()
        .filter(|record| {
            words.is_empty() || {
                let text = fields
                    .iter()
                    .map(|field| lists::shown(record, field, titles))
                    .collect::<Vec<_>>()
                    .join("\n")
                    .to_lowercase();

                words.iter().all(|word| text.contains(word))
            }
        })
        .collect()
}

/// Put records in the order of a field. Those without a value come last either way.
pub fn sort(records: &mut [&Record], field: &Field, titles: &Titles, descending: bool) {
    records.sort_by(|one, other| {
        let (left, right) = (one.values.0.get(&field.id), other.values.0.get(&field.id));

        let order = match (left, right) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Greater,
            (Some(_), None) => return std::cmp::Ordering::Less,
            (Some(Value::Number(left)), Some(Value::Number(right))) if field.is_countable() => left
                .as_f64()
                .unwrap_or_default()
                .total_cmp(&right.as_f64().unwrap_or_default()),
            // A choice goes by the order its list has...
            _ if field.kind == FieldKind::Choice => {
                let place = |record: &Record| {
                    let text = record.text(field);

                    field
                        .choices
                        .iter()
                        .position(|choice| *choice == text)
                        .unwrap_or(usize::MAX)
                };

                place(one).cmp(&place(other))
            }
            _ => lists::shown(one, field, titles)
                .to_lowercase()
                .cmp(&lists::shown(other, field, titles).to_lowercase()),
        };

        if descending { order.reverse() } else { order }
    });
}

/// What the records on screen are linked to.
fn linked(field: &Field, titles: &Titles, shown: &[&Record]) -> Vec<Pick> {
    let Some(titles) = field.list.and_then(|list| titles.get(&list)) else {
        return Vec::new();
    };
    let ids: BTreeSet<u64> = shown
        .iter()
        .filter_map(|record| record.values.0.get(&field.id)?.as_u64())
        .collect();

    ids.into_iter()
        .filter_map(|id| {
            Some(Pick {
                id,
                title: titles.get(&id)?.clone(),
            })
        })
        .collect()
}

fn figures(Loaded { list, records }: &Loaded, part: &TotalsPart, today: Date) -> Vec<Figure> {
    part.totals
        .iter()
        .map(|total| {
            let field = total.field.as_deref().and_then(|id| list.field(id));
            let within = within(records, total.period, total.date_field.as_deref(), today);

            Figure {
                label: total.label.clone(),
                value: measured(total.measure, field, &within),
                currency: field
                    .filter(|_| total.measure != Measure::Count)
                    .and_then(|field| field.currency.clone()),
            }
        })
        .collect()
}

/// The records from a time that has begun and isn't over.
fn within<'a>(records: &'a [Record], period: Option<Period>, field: Option<&str>, today: Date) -> Vec<&'a Record> {
    let (Some(period), Some(field)) = (period, field) else {
        return records.iter().collect();
    };
    let is_in = |day: Date| match period {
        Period::Today => day == today,
        Period::ThisWeek => {
            let monday = |day: Date| day.weekday().since(Weekday::Monday);
            let start = today.saturating_sub(laravel::time::Span::new().days(monday(today)));

            day >= start && day < start.saturating_add(laravel::time::Span::new().days(7))
        }
        Period::ThisMonth => (day.year(), day.month()) == (today.year(), today.month()),
        Period::ThisYear => day.year() == today.year(),
    };

    records
        .iter()
        .filter(|record| {
            record
                .values
                .0
                .get(field)
                .and_then(Value::as_str)
                .and_then(|day| day.parse().ok())
                .is_some_and(is_in)
        })
        .collect()
}

fn measured(measure: Measure, field: Option<&Field>, records: &[&Record]) -> Option<f64> {
    if measure == Measure::Count {
        return Some(as_number(records.len()));
    }

    // The field may have been taken away since...
    let field = field?;

    match measure {
        Measure::Average => {
            let filled = records
                .iter()
                .filter(|record| record.values.0.contains_key(&field.id))
                .count();

            (filled > 0).then(|| sum(field, records) / as_number(filled))
        }
        _ => Some(sum(field, records)),
    }
}

/// A field of these records added up.
pub fn sum(field: &Field, records: &[&Record]) -> f64 {
    let values = records
        .iter()
        .filter_map(|record| record.values.0.get(&field.id)?.as_f64());

    // Cents add up exactly when they're whole numbers. Any other number may have more digits...
    if field.kind == FieldKind::Money {
        values.map(|value| (value * 100.0).round()).sum::<f64>() / 100.0
    } else {
        values.sum()
    }
}

/// There are never so many records that this loses any.
fn as_number(count: usize) -> f64 {
    u32::try_from(count).map_or(f64::INFINITY, f64::from)
}

fn breakdown(Loaded { list, records }: &Loaded, part: &BreakdownPart, titles: &Titles, today: Date) -> Option<Chart> {
    let by = list.field(&part.by)?;
    let field = part.field.as_deref().and_then(|id| list.field(id));
    let months = by.kind == FieldKind::Date;
    let mut groups: BTreeMap<String, Vec<&Record>> = BTreeMap::new();

    for record in within(records, part.period, part.date_field.as_deref(), today) {
        let mut label = lists::shown(record, by, titles);

        if months {
            label.truncate(7);
        }

        groups.entry(label).or_default().push(record);
    }

    let mut values: Vec<(String, f64)> = groups
        .into_iter()
        .filter_map(|(label, records)| {
            let label = if label.is_empty() { "None".to_owned() } else { label };

            Some((label, measured(part.measure, field, &records)?))
        })
        .collect();
    let mut chart = part.chart;

    if months {
        // The latest ones, oldest first. Without a date, a record is in no month...
        values.retain(|(label, _)| label != "None");
        values.drain(..values.len().saturating_sub(MAX_BARS));
    } else {
        values.sort_by(|(_, one), (_, other)| other.total_cmp(one));
    }

    let whole: f64 = values.iter().map(|(_, value)| value).sum();
    let adds_up = part.measure != Measure::Average;

    // Parts of a whole have to add up to something, with none below zero...
    if chart == ChartKind::Share && (months || !adds_up || whole <= 0.0 || values.iter().any(|(_, value)| *value < 0.0))
    {
        chart = ChartKind::Bar;
    }

    let most = if chart == ChartKind::Share {
        MAX_SHARES
    } else {
        MAX_BARS
    };

    if values.len() > most && adds_up {
        let rest = values.drain(most - 1..).map(|(_, value)| value).sum();
        values.push(("Others".to_owned(), rest));
    }

    values.truncate(most);

    let (labels, values) = values.into_iter().map(|(label, value)| (label, Some(value))).unzip();

    Some(Chart {
        chart,
        labels,
        series: vec![Series {
            name: field.map_or_else(|| list.name.clone(), |field| field.name.clone()),
            values,
        }],
        currency: field
            .filter(|_| part.measure != Measure::Count)
            .and_then(|field| field.currency.clone()),
        months,
    })
}

/// Which part of which version of a page someone used.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub revision: u32,
    /// Counted from zero.
    pub block: usize,
}

const NOT_HERE: &str = "This page doesn't let anyone do that.";

/// The list behind a part of a page, if people `can` do this there with these fields. The page as it is now
/// decides, never the copy someone still has open.
pub async fn allowed(page: &Page, spot: Spot, can: Can, values: &Values) -> laravel::Result<List> {
    if spot.revision != page.revision {
        invalid!(page => "This page changed meanwhile. Look at it again, then try once more.");
    }

    let latest = super::pages::latest(page).await?;
    let Some(Block::Records { part, .. }) = latest.blocks.0.into_iter().nth(spot.block) else {
        return Err(laravel::abort_with(403, NOT_HERE));
    };

    if !part.can.contains(&can) || values.keys().any(|field| !part.fields.contains(field)) {
        return Err(laravel::abort_with(403, NOT_HERE));
    }

    let space_id = Nano::find_or_fail(page.nano_id).await?.space_id;

    match lists::find(space_id, part.list).await? {
        Some(list) => Ok(list),
        None => invalid!(page => "This list was deleted."),
    }
}
