//! The parts of a page that show a list. A page only says which list, which of its fields and what people
//! may do there. The records stay in the list, and `actions::page_lists` checks everything.

use laravel::ai;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use super::block::ChartKind;
use super::list::{MAX_FIELDS, MAX_NAME};

const MAX_TOTALS: usize = 8;

/// The records of a list, to look at and to work with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ai::Schema)]
pub struct RecordsPart {
    /// The list's id.
    pub list: u64,
    /// The names of the fields to show, in order. This part of the page has no others, for reading or for
    /// changing.
    pub fields: Vec<String>,
    /// What people may do here, usually all three. Leave it empty to only show the records. This and
    /// `fields` guide people, and keep nothing from them: everyone in the space can open the list itself.
    pub can: Vec<Can>,
    pub view: RecordsView,
    /// Only for a board: the choice that gets a column for everything it can be.
    pub group_by: Option<String>,
    /// The name of a field. Without it, the records added last come first.
    pub sort_by: Option<String>,
    /// Whether the largest or latest comes first.
    pub descending: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum Can {
    Add,
    Change,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum RecordsView {
    /// Rows to search, with a button to add one.
    Table,
    /// Cards in columns, such as the steps of a sale.
    Board,
    /// Only a form that adds a record, always open. Put it above a table for something people add to often.
    Form,
}

/// Figures from a list, side by side. They follow the records by themselves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ai::Schema)]
pub struct TotalsPart {
    /// The list's id.
    pub list: u64,
    pub totals: Vec<Total>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ai::Schema)]
pub struct Total {
    /// What it's about, such as Spent this month.
    pub label: String,
    pub measure: Measure,
    /// The number or money to add up. Leave it out to count.
    pub field: Option<String>,
    /// Only records from this time, by `date_field`.
    pub period: Option<Period>,
    pub date_field: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum Measure {
    /// How many records there are.
    Count,
    Sum,
    Average,
}

/// By the clock of whoever is looking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    Today,
    /// From Monday on.
    ThisWeek,
    ThisMonth,
    ThisYear,
}

/// A chart of a list, such as what was spent on what. It follows the records by itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ai::Schema)]
pub struct BreakdownPart {
    /// The list's id.
    pub list: u64,
    /// The field to split by. A date is split into months.
    pub by: String,
    pub measure: Measure,
    /// The number or money to add up. Leave it out to count.
    pub field: Option<String>,
    pub chart: ChartKind,
    /// Only records from this time, by `date_field`.
    pub period: Option<Period>,
    pub date_field: Option<String>,
}

impl RecordsPart {
    pub fn check(&self) -> Result<(), String> {
        if self.fields.is_empty() || self.fields.len() > MAX_FIELDS {
            return Err(format!("Give it 1 to {MAX_FIELDS} `fields`."));
        }

        if self.view == RecordsView::Board && self.group_by.is_none() {
            return Err("A board needs `group_by`.".to_owned());
        }

        if self.view == RecordsView::Form && !self.can.contains(&Can::Add) {
            return Err("People can't use a form unless they `can` add.".to_owned());
        }

        Ok(())
    }
}

impl TotalsPart {
    pub fn check(&self) -> Result<(), String> {
        if self.totals.is_empty() || self.totals.len() > MAX_TOTALS {
            return Err(format!("Give it 1 to {MAX_TOTALS} `totals`."));
        }

        for total in &self.totals {
            let length = total.label.trim().chars().count();

            if length == 0 || length > MAX_NAME {
                return Err(format!("A `label` has 1 to {MAX_NAME} characters."));
            }

            check_measure(total.measure, total.field.as_deref())?;
            check_period(total.period, total.date_field.as_deref())?;
        }

        Ok(())
    }
}

impl BreakdownPart {
    pub fn check(&self) -> Result<(), String> {
        check_measure(self.measure, self.field.as_deref())?;
        check_period(self.period, self.date_field.as_deref())
    }
}

fn check_measure(measure: Measure, field: Option<&str>) -> Result<(), String> {
    match (measure, field) {
        (Measure::Sum | Measure::Average, None) => Err("Say which `field` to add up.".to_owned()),
        _ => Ok(()),
    }
}

fn check_period(period: Option<Period>, date_field: Option<&str>) -> Result<(), String> {
    match (period, date_field) {
        (Some(_), None) => Err("A `period` needs a `date_field`.".to_owned()),
        _ => Ok(()),
    }
}
