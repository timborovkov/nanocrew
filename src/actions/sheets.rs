//! What a spreadsheet is made of. Its source is JSON, kept with one row on each line, so its nano can read it in
//! parts and change one row. Only the browser works out formulas (`lib/formulas.ts`).

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write;

use serde::{Deserialize, Serialize};
use serde_json::Number;

use crate::models::Block;
use crate::services::csv;

const MAX_SHEETS: usize = 20;
const MAX_ROWS: usize = 5_000;
const MAX_COLUMNS: usize = 100;
/// More than this takes a browser long to draw and to work out.
const MAX_CELLS: usize = 20_000;
const MAX_CELL: usize = 5_000;
/// The longest name that Excel takes, and what it refuses in one.
const MAX_NAME: usize = 31;
const NOT_IN_NAMES: [char; 7] = ['[', ']', ':', '*', '?', '/', '\\'];

const PREVIEW_ROWS: usize = 4;
const PREVIEW_COLUMNS: usize = 4;
const PREVIEW_CHARS: usize = 60;

/// Past this, a number loses digits on its way through JavaScript.
const MAX_NUMBER: f64 = 9_007_199_254_740_991.0;

/// Every function there is. `lib/formulas.ts` has the same ones, and none can load or send anything, because a
/// stranger may have written the formula. What isn't here never gets into a file for Excel either.
pub const FUNCTIONS: &[&str] = &[
    "ABS",
    "AND",
    "AVERAGE",
    "AVERAGEIF",
    "CONCATENATE",
    "COUNT",
    "COUNTA",
    "COUNTIF",
    "IF",
    "IFERROR",
    "LEN",
    "LOWER",
    "MAX",
    "MEDIAN",
    "MIN",
    "MOD",
    "NOT",
    "OR",
    "ROUND",
    "ROUNDDOWN",
    "ROUNDUP",
    "SUM",
    "SUMIF",
    "SUMPRODUCT",
    "TRIM",
    "UPPER",
];

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Book {
    pub sheets: Vec<Sheet>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sheet {
    pub name: String,
    /// How the numbers in a column look, by its letters.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub formats: BTreeMap<String, String>,
    /// The first one has the names of the columns.
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged, expecting = "a cell is text, a number, true, false or null")]
pub enum Cell {
    Flag(bool),
    Number(Number),
    /// A formula, if it starts with `=`.
    Text(String),
    Empty,
}

/// The source as it's kept, if it can be read. A CSV file becomes a spreadsheet with one sheet.
pub fn tidy(source: &str) -> Option<String> {
    read(source).ok().map(|book| write(&book))
}

pub fn check(source: &str) -> Result<(), String> {
    let Book { sheets } = read(source)?;

    if sheets.is_empty() || sheets.len() > MAX_SHEETS {
        return Err(format!("A spreadsheet has 1 to {MAX_SHEETS} sheets."));
    }

    let mut names = HashSet::new();
    let mut cells = 0;

    for sheet in &sheets {
        check_name(&sheet.name)?;

        if !names.insert(sheet.name.to_lowercase()) {
            return Err(format!("Two sheets are called \"{}\".", sheet.name));
        }

        check_sheet(sheet).map_err(|reason| format!("In the sheet \"{}\": {reason}", sheet.name))?;
        cells += sheet.rows.iter().map(Vec::len).sum::<usize>();
    }

    if cells > MAX_CELLS {
        return Err(format!(
            "It has {cells} cells, and {MAX_CELLS} is the most. Leave out what nobody needs, or make several."
        ));
    }

    Ok(())
}

fn check_name(name: &str) -> Result<(), String> {
    let fits = !name.trim().is_empty()
        && name.chars().count() <= MAX_NAME
        && !name.contains(NOT_IN_NAMES)
        && !name.contains(char::is_control)
        && !name.starts_with('\'')
        && !name.ends_with('\'');

    if fits {
        Ok(())
    } else {
        Err(format!(
            "A sheet's name has 1 to {MAX_NAME} characters, and none of [ ] : * ? / \\ in it."
        ))
    }
}

fn check_sheet(sheet: &Sheet) -> Result<(), String> {
    if sheet.rows.len() > MAX_ROWS {
        return Err(format!("{MAX_ROWS} rows is the most."));
    }

    for (column, format) in &sheet.formats {
        if column_number(column).is_none() {
            return Err(format!(
                "\"{column}\" in `formats` isn't a column. Use its letters, such as B."
            ));
        }

        let is_money = format
            .strip_prefix("money ")
            .is_some_and(|currency| currency.len() == 3 && currency.chars().all(|char| char.is_ascii_uppercase()));

        if !is_money && !matches!(format.as_str(), "number" | "percent") {
            return Err(format!(
                "\"{format}\" isn't a format. There's number, percent, and money with a currency, such as money EUR."
            ));
        }
    }

    for (index, row) in sheet.rows.iter().enumerate() {
        let number = index + 1;

        if row.len() > MAX_COLUMNS {
            return Err(format!(
                "Row {number} has {} cells, and {MAX_COLUMNS} is the most.",
                row.len()
            ));
        }

        for cell in row {
            if let Cell::Number(written) = cell
                && written.as_f64().is_none_or(|written| written.abs() > MAX_NUMBER)
            {
                return Err(format!(
                    "A number in row {number} has too many digits to keep them all. Write it as text, such as \"{written}\"."
                ));
            }

            let Cell::Text(text) = cell else { continue };

            if text.len() > MAX_CELL {
                return Err(format!(
                    "A cell in row {number} is too long. Up to {MAX_CELL} bytes fit in one."
                ));
            }

            if let Some(name) = text.strip_prefix('=').and_then(unknown_function) {
                return Err(format!(
                    "A formula in row {number} uses {name}, which isn't there. These are: {}.",
                    FUNCTIONS.join(", ")
                ));
            }
        }
    }

    Ok(())
}

/// The first function in a formula that nobody can work out here.
fn unknown_function(formula: &str) -> Option<String> {
    let mut name = String::new();
    let mut quote = None;

    for next in formula.chars() {
        if let Some(end) = quote {
            if next == end {
                quote = None;
            }

            continue;
        }

        match next {
            // A text, or the name of a sheet...
            '"' | '\'' => {
                quote = Some(next);
                name.clear();
            }
            '(' if !name.is_empty() => {
                if !FUNCTIONS.contains(&name.to_ascii_uppercase().as_str()) {
                    return Some(name);
                }

                name.clear();
            }
            next if next.is_alphanumeric() || matches!(next, '.' | '_') => name.push(next),
            _ => name.clear(),
        }
    }

    None
}

/// Counts from 1, and is nothing past the last column there can be.
fn column_number(letters: &str) -> Option<usize> {
    if letters.is_empty() || letters.len() > 2 || !letters.bytes().all(|letter| letter.is_ascii_uppercase()) {
        return None;
    }

    let number = letters
        .bytes()
        .fold(0, |number, letter| number * 26 + usize::from(letter - b'A') + 1);

    (number <= MAX_COLUMNS).then_some(number)
}

fn read(source: &str) -> Result<Book, String> {
    if source.trim_start().starts_with('{') {
        return serde_json::from_str(source).map_err(|error| {
            format!("That isn't a spreadsheet: {error}. It's {{\"sheets\":[{{\"name\":\"Costs\",\"rows\":[[\"What\",\"Price\"],[\"Tea\",3.5]]}}]}}, or CSV.")
        });
    }

    let rows = csv::read(source)?
        .into_iter()
        .map(|row| row.into_iter().map(from_csv).collect())
        .collect();

    Ok(Book {
        sheets: vec![Sheet {
            name: "Sheet 1".to_owned(),
            formats: BTreeMap::new(),
            rows,
        }],
    })
}

/// Only what's written just as we'd write the number is one, so 007 and a phone number stay what they are.
fn from_csv(text: String) -> Cell {
    if text.is_empty() {
        return Cell::Empty;
    }

    match text.parse::<Number>() {
        Ok(number)
            if number.to_string() == text && number.as_f64().is_some_and(|number| number.abs() <= MAX_NUMBER) =>
        {
            Cell::Number(number)
        }
        // One apostrophe in front only says that it's text, so a name like 't Hooft needs another...
        _ if text.starts_with('\'') && !text.starts_with("'=") => Cell::Text(format!("'{text}")),
        _ => Cell::Text(text),
    }
}

fn write(book: &Book) -> String {
    let mut source = String::from("{\"sheets\":[");

    for (index, sheet) in book.sheets.iter().enumerate() {
        if index > 0 {
            source.push(',');
        }

        let _ = write!(source, "\n{{\"name\":{}", json(&sheet.name));

        if !sheet.formats.is_empty() {
            let _ = write!(source, ",\"formats\":{}", json(&sheet.formats));
        }

        source.push_str(",\"rows\":[");

        for (index, row) in sheet.rows.iter().enumerate() {
            source.push_str(if index > 0 { ",\n" } else { "\n" });
            source.push_str(&json(row));
        }

        source.push_str("\n]}");
    }

    source + "\n]}\n"
}

fn json(value: &impl Serialize) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// The top left corner, for a card in the chat. What a formula comes to isn't known here, so its cell stays empty.
pub fn preview(source: &str) -> Vec<Block> {
    let Some(sheet) = read(source).ok().and_then(|book| book.sheets.into_iter().next()) else {
        return Vec::new();
    };
    let width = sheet.rows.iter().map(Vec::len).max().unwrap_or(0).min(PREVIEW_COLUMNS);
    let mut rows = sheet.rows.iter().take(PREVIEW_ROWS + 1).map(|row| {
        (0..width)
            .map(|column| row.get(column).map_or_else(String::new, Cell::preview))
            .collect::<Vec<_>>()
    });

    let Some(columns) = rows.next().filter(|_| width > 0) else {
        return Vec::new();
    };

    vec![Block::Table {
        title: None,
        columns,
        rows: rows.collect(),
    }]
}

impl Cell {
    fn preview(&self) -> String {
        match self {
            Self::Flag(flag) => flag.to_string().to_uppercase(),
            Self::Number(number) => number.to_string(),
            Self::Text(text) if text.starts_with('=') => String::new(),
            Self::Text(text) => text
                .strip_prefix('\'')
                .unwrap_or(text)
                .chars()
                .take(PREVIEW_CHARS)
                .collect(),
            Self::Empty => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(rows: &str) -> String {
        format!("{{\"sheets\":[{{\"name\":\"Costs\",\"rows\":{rows}}}]}}")
    }

    #[test]
    fn it_is_kept_with_a_row_on_each_line() {
        let source = r#"{ "sheets": [
            { "name": "Costs", "formats": { "B": "money EUR" }, "rows": [["What", "Price"], ["Tea", 3.50], ["Paid", true, null]] },
            { "name": "Empty", "rows": [] }
        ] }"#;
        let kept = tidy(source).expect("a spreadsheet");

        assert_eq!(
            kept,
            "{\"sheets\":[\n{\"name\":\"Costs\",\"formats\":{\"B\":\"money EUR\"},\"rows\":[\n[\"What\",\"Price\"],\n\
             [\"Tea\",3.5],\n[\"Paid\",true,null]\n]},\n{\"name\":\"Empty\",\"rows\":[\n]}\n]}\n"
        );
        assert_eq!(check(&kept), Ok(()));
        assert_eq!(tidy(&kept).as_deref(), Some(kept.as_str()));
    }

    #[test]
    fn a_csv_file_becomes_one() {
        let kept =
            tidy("Name;Phone;Amount\nAda;0401234567;-3.5\nBo;+358 40;=C2*2\nCy;12345678901234567;\n").expect("rows");

        assert!(kept.contains("[\"Ada\",\"0401234567\",-3.5]"), "{kept}");
        assert!(kept.contains("[\"Bo\",\"+358 40\",\"=C2*2\"]"), "{kept}");
        // JavaScript would show another number...
        assert!(kept.contains("[\"Cy\",\"12345678901234567\",null]"), "{kept}");
        assert_eq!(check(&kept), Ok(()));

        let kept = tidy("Name;Sum\n't Hooft;'=A1\n").expect("rows");
        assert!(kept.contains("[\"''t Hooft\",\"'=A1\"]"), "{kept}");
    }

    #[test]
    fn what_does_not_work_is_refused() {
        let wide = format!("[[{}1]]", "1,".repeat(MAX_COLUMNS));
        let long = format!("[{}[1]]", "[1],".repeat(MAX_ROWS));
        let many = format!("[{}[1]]", format!("[{}1],", "1,".repeat(99)).repeat(MAX_CELLS / 100));

        for (source, reason) in [
            (book("[[[1]]]"), "a cell is text"),
            (book(&wide), "101 cells"),
            (book(&long), "5000 rows"),
            (book("[[12345678901234567]]"), "too many digits"),
            (book(&many), "20001 cells"),
            (book(&format!("[[\"{}\"]]", "a".repeat(MAX_CELL + 1))), "too long"),
            (
                book(r#"[["=IF(A1, hyperlink(\"https://a.test\"))"]]"#),
                "uses hyperlink",
            ),
            (book("[]").replace("Costs", "a/b"), "name"),
            (book("[]").replace("Costs", ""), "name"),
            (
                book("[]").replace("\"rows\"", "\"formats\":{\"b\":\"number\"},\"rows\""),
                "column",
            ),
            (
                book("[]").replace("\"rows\"", "\"formats\":{\"B\":\"euro\"},\"rows\""),
                "format",
            ),
            (book("[]").replace("\"rows\"", "\"colour\":1,\"rows\""), "colour"),
            (r#"{"sheets":[]}"#.to_owned(), "1 to 20"),
            (
                r#"{"sheets":[{"name":"A","rows":[]},{"name":"a","rows":[]}]}"#.to_owned(),
                "called",
            ),
            ("Name\n\"Oats".to_owned(), "never ends"),
        ] {
            let refused = check(&source).expect_err(reason);
            assert!(refused.contains(reason), "{reason}: {refused}");
        }
    }

    #[test]
    fn words_in_a_formula_are_no_functions() {
        for formula in [
            "SUM(B2:B9)*(1+C1)",
            "sum('Costs (old)'!A1:A2)",
            "IF(A1=\"WEBSERVICE(\",1,(2))",
        ] {
            assert_eq!(unknown_function(formula), None, "{formula}");
        }

        assert_eq!(unknown_function("1+WEBSERVICE(A1)").as_deref(), Some("WEBSERVICE"));
        assert_eq!(unknown_function("_xlfn.IMAGE(A1)").as_deref(), Some("_xlfn.IMAGE"));
    }

    #[test]
    fn a_card_shows_the_top_left_corner() {
        let source = book(r#"[["What","Price"],["Tea",3.5],["Sum","=B2"],["'=x",true]]"#);

        assert_eq!(
            preview(&source),
            [Block::Table {
                title: None,
                columns: vec!["What".to_owned(), "Price".to_owned()],
                rows: [["Tea", "3.5"], ["Sum", ""], ["=x", "TRUE"]]
                    .map(|row| row.map(str::to_owned).to_vec())
                    .to_vec(),
            }]
        );
        assert!(preview(&book("[]")).is_empty());
    }
}
