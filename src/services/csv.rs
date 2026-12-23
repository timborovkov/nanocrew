//! Reading and writing CSV files, which other programs open too.

/// Marks a file as UTF-8, or Excel gets anything beyond ASCII wrong.
const MARK: char = '\u{feff}';

/// Rows as a file, with every cell safe to open in a spreadsheet.
pub fn write(rows: &[Vec<Cell>]) -> String {
    let mut file = String::from(MARK);

    for row in rows {
        let cells: Vec<String> = row.iter().map(Cell::quoted).collect();

        file.push_str(&cells.join(","));
        file.push_str("\r\n");
    }

    file
}

pub enum Cell {
    /// Words from anyone, which a spreadsheet must never run.
    Text(String),
    /// A number, a date or something else that's only ours, as it is. `-3` stays a number.
    Plain(String),
}

impl Cell {
    fn quoted(&self) -> String {
        let text = match self {
            Self::Text(text) => guarded(text),
            Self::Plain(text) => text.clone(),
        };

        if text.contains(['"', ',', ';', '\t', '\r', '\n']) || text.trim() != text {
            format!("\"{}\"", text.replace('"', "\"\""))
        } else {
            text
        }
    }
}

const RUNS: [char; 8] = ['=', '+', '-', '@', '＝', '＋', '－', '＠'];

/// What another program may take for the end of a cell in the middle of a text, whatever the quotes say. A
/// comma isn't here, because that's what's between ours.
const ENDS: [char; 4] = [';', '\t', '\r', '\n'];

/// A spreadsheet runs a cell that starts like this. Some also know the wide forms.
fn is_formula(text: &str) -> bool {
    text.trim_start_matches('\'')
        .trim_start_matches(' ')
        .starts_with(|first| RUNS.contains(&first) || matches!(first, '\t' | '\r' | '\n'))
}

/// The same after one of `ENDS`. Quotes may be gone by the time the cell is read.
fn is_formula_inside(text: &str) -> bool {
    text.trim_start_matches('\'')
        .trim_start_matches([' ', '"'])
        .starts_with(RUNS)
}

/// Where a cell can begin in a text for some program, and whether that would run what follows.
fn starts(text: &str) -> impl Iterator<Item = (usize, bool)> {
    let inside = text
        .match_indices(ENDS)
        .map(|(at, _)| at + 1)
        .map(|at| (at, is_formula_inside(&text[at..])));

    std::iter::once((0, is_formula(text))).chain(inside)
}

/// An apostrophe in front says that it's only text.
fn guarded(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    let mut done = 0;

    for (at, _) in starts(text).filter(|(_, runs)| *runs) {
        safe.push_str(&text[done..at]);
        safe.push('\'');
        done = at;
    }

    safe + &text[done..]
}

/// Take those apostrophes off again. How many there are makes no difference to whether a text would run,
/// so this finds exactly the ones that `guarded` put there.
pub fn unguarded(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut done = 0;

    for (at, _) in starts(text).filter(|(at, runs)| *runs && text[*at..].starts_with('\'')) {
        plain.push_str(&text[done..at]);
        done = at + 1;
    }

    plain + &text[done..]
}

/// What's between the cells: whichever of these is most often in the first row, outside of quotes.
fn separator(file: &str) -> char {
    let mut is_quoted = false;
    let mut counts = [('\t', 0), (';', 0), (',', 0)];

    for next in file.chars() {
        match next {
            '"' => is_quoted = !is_quoted,
            '\r' | '\n' if !is_quoted => break,
            next if !is_quoted => counts
                .iter_mut()
                .filter(|(mark, _)| *mark == next)
                .for_each(|(_, count)| *count += 1),
            _ => {}
        }
    }

    counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map_or(',', |(mark, _)| mark)
}

/// The rows of a file. Its first one says whether commas, semicolons or tabs are between the cells.
/// Empty lines don't count.
pub fn read(file: &str) -> Result<Vec<Vec<String>>, String> {
    let file = file.strip_prefix(MARK).unwrap_or(file);
    let between = separator(file);

    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut is_quoted = false;
    let mut was_quoted = false;
    let mut rest = file.chars().peekable();

    let mut end_row = |row: &mut Vec<String>, cell: &mut String| {
        row.push(std::mem::take(cell));
        let row = std::mem::take(row);

        if row.iter().any(|cell| !cell.trim().is_empty()) {
            rows.push(row);
        }
    };

    while let Some(next) = rest.next() {
        if is_quoted {
            match next {
                '"' if rest.peek() == Some(&'"') => {
                    rest.next();
                    cell.push('"');
                }
                '"' => is_quoted = false,
                next => cell.push(next),
            }

            continue;
        }

        match next {
            '"' if cell.is_empty() && !was_quoted => {
                is_quoted = true;
                was_quoted = true;
            }
            '\r' if rest.peek() == Some(&'\n') => {}
            '\r' | '\n' => {
                end_row(&mut row, &mut cell);
                was_quoted = false;
            }
            next if next == between => {
                row.push(std::mem::take(&mut cell));
                was_quoted = false;
            }
            next => cell.push(next),
        }
    }

    if is_quoted {
        return Err("A cell in this file starts with a quote and never ends.".to_owned());
    }

    end_row(&mut row, &mut cell);

    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spreadsheet_runs_nothing_from_a_file_and_it_reads_back_the_same() {
        for text in [
            "=HYPERLINK(\"https://evil.test\",\"Hi\")",
            "+1",
            "-1+2",
            "@SUM(A1)",
            "\t=1",
            "  =1",
            "'=1",
            "''-1",
            "＝1",
            "\n=1",
        ] {
            let file = write(&[vec![Cell::Text(text.to_owned())]]);
            let cell = file.trim_start_matches(MARK).trim_start_matches('"');
            assert!(cell.starts_with('\''), "{file}");

            let rows = read(&file).expect("it reads");
            assert_eq!(unguarded(&rows[0][0]), text);
        }

        // Nothing gets one that doesn't need it...
        for text in ["Oats", "'twas", "a=b", "5-3", "O'Neill, \"Jo\"\r\nand more"] {
            let file = write(&[vec![Cell::Text(text.to_owned())]]);
            assert!(!file.contains(&format!("'{text}")), "{file}");
            assert_eq!(unguarded(&read(&file).expect("it reads")[0][0]), text);
        }

        assert_eq!(write(&[vec![Cell::Plain("-3".to_owned())]]), "\u{feff}-3\r\n");
    }

    #[test]
    fn nothing_in_the_middle_of_a_text_runs_either() {
        for (text, safe) in [
            ("a;=1+1;b", "a;'=1+1;b"),
            ("a\t@SUM(A1)", "a\t'@SUM(A1)"),
            ("a\r\n+1\r-1", "a\r\n'+1\r'-1"),
            ("a; =1;\"＝1", "a;' =1;'\"＝1"),
            // Some had one before...
            ("a;'=1", "a;''=1"),
            ("'=1;''=1;'b", "''=1;'''=1;'b"),
            ("a;'", "a;'"),
            ("Oats; milk\n\nand 5-3=2", "Oats; milk\n\nand 5-3=2"),
        ] {
            assert_eq!(guarded(text), safe);

            let file = write(&[vec![Cell::Text("x".to_owned()), Cell::Text(text.to_owned())]]);
            assert_eq!(unguarded(&read(&file).expect("it reads")[0][1]), text);
        }

        // Every short text comes back as it was...
        let letters = ['a', '\'', '=', ';', ' ', '"', '\n', '\r'];
        for number in 0..letters.len().pow(5) {
            let text: String = (0..5)
                .map(|at| letters[number / letters.len().pow(at) % letters.len()])
                .collect();
            assert_eq!(unguarded(&guarded(&text)), text, "{text:?}");
        }
    }

    #[test]
    fn files_of_other_programs_read_too() {
        let rows = [vec!["Name", "Amount"], vec!["Oats, rolled", "3,50"], vec!["", "2"]];

        for file in [
            "Name;Amount\r\nOats, rolled;3,50\r\n\r\n;2\r\n",
            "\u{feff}Name,Amount\n\"Oats, rolled\",\"3,50\"\n,2",
            "Name\tAmount\nOats, rolled\t3,50\n  \t\n\t2\n",
        ] {
            assert_eq!(read(file).expect("it reads"), rows, "{file:?}");
        }

        // What's inside a name says nothing about what's between them, nor does the end of a line there...
        assert_eq!(
            read("\"Name; first; last\",\"How\nmuch, really\"\nOats,3"),
            Ok(vec![
                vec!["Name; first; last".to_owned(), "How\nmuch, really".to_owned()],
                vec!["Oats".to_owned(), "3".to_owned()],
            ])
        );

        assert!(read("Name\n\"Oats").is_err());
        assert_eq!(read(""), Ok(Vec::new()));
    }
}
