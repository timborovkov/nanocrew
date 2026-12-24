//! Text in quoted-printable whose own line in the head isn't signed.
//!
//! Phones send any text with a curly apostrophe or an emoji like that. Someone could also write `=C3=A9`
//! as it is, and then claiming that it's encoded shows other words than theirs. So it only counts if it's
//! written as programs do it, and if every word could be read before too: only what can't be written
//! plainly may be encoded, and never whole words. Base64 has no such difference, because nobody can read
//! any of it, so there it's never certain.

use crate::services::hidden::has_hidden;

/// The longest a line can be, and what it at least has before a program breaks it.
const MAX_LINE: usize = 76;
const MIN_BROKEN: usize = 60;

/// How many encoded letters may be next to each other. Two are enough for `ß` after `ö` or a flag. More
/// could be a word that whoever wrote it couldn't read.
const MAX_LETTERS: usize = 2;

/// What it says, if it can't be anything but quoted-printable.
pub(super) fn certain_text(body: &[u8]) -> Option<String> {
    let mut text = Vec::with_capacity(body.len());
    let mut is_certain = false;
    let body = body.strip_suffix(b"\r\n").unwrap_or(body);

    for line in body.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let goes_on = line.ends_with(b"=");

        if line.len() > MAX_LINE || goes_on && line.len() < MIN_BROKEN || line.ends_with(b" ") || line.ends_with(b"\t")
        {
            return None;
        }

        is_certain |= decode(line.strip_suffix(b"=").unwrap_or(line), &mut text)? || goes_on;

        if !goes_on {
            text.extend_from_slice(b"\r\n");
        }
    }

    let text = String::from_utf8(text).ok()?;

    (is_certain && !has_hidden(&text.replace("\r\n", "\n")) && has_no_encoded_words(&text)).then_some(text)
}

/// Returns whether it has a letter or sign that has to be encoded. None if something is encoded that no
/// program would.
fn decode(line: &[u8], text: &mut Vec<u8>) -> Option<bool> {
    let start = text.len();
    let mut has_needed = false;
    let mut at = 0;

    while let Some(&byte) = line.get(at) {
        if byte != b'=' {
            if !byte.is_ascii() {
                return None;
            }

            text.push(byte);
            at += 1;
            continue;
        }

        let digits = line.get(at + 1..at + 3)?;

        // Programs write them in capitals...
        if digits.iter().any(u8::is_ascii_lowercase) {
            return None;
        }

        let byte = u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?;
        at += 3;

        let is_first = text.len() == start;
        let is_usual = match byte {
            b'=' => true,
            b' ' | b'\t' => at == line.len(),
            // Old servers change a line that begins with these...
            b'.' | b'F' => is_first,
            _ => !byte.is_ascii(),
        };

        if !is_usual {
            return None;
        }

        has_needed |= !byte.is_ascii();
        text.push(byte);
    }

    Some(has_needed)
}

fn has_no_encoded_words(text: &str) -> bool {
    // Flags are made of letters too...
    let is_letter =
        |char: char| !char.is_ascii() && (char.is_alphanumeric() || matches!(char, '\u{1f1e6}'..='\u{1f1ff}'));
    let mut in_row = 0;

    text.chars().all(|char| {
        in_row = if is_letter(char) { in_row + 1 } else { 0 };
        in_row <= MAX_LETTERS
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_programs_write_is_certain() {
        let long = "a word ".repeat(9);

        for (body, expected) in [
            (
                "It=E2=80=99s fine =F0=9F=98=80\r\n",
                "It’s fine \u{1f600}\r\n".to_owned(),
            ),
            (
                "Gr=C3=B6=C3=9Fe, 1 =3D 1=20\r\nAda",
                "Größe, 1 = 1 \r\nAda\r\n".to_owned(),
            ),
            (
                &format!("{long}and=\r\n one more\r\n"),
                format!("{long}and one more\r\n"),
            ),
        ] {
            assert_eq!(certain_text(body.as_bytes()), Some(expected), "{body}");
        }

        for body in [
            // Someone's own signs...
            "a =3D b\r\n",
            "if a =\r\nb\r\n",
            "a=b, =E2=80=99\r\n",
            "=e2=80=99\r\n",
            // Letters that need no sign, or a line break...
            "=E2=80=99 =44=65=6C=65=74=65\r\n",
            "=E2=80=99=0D=0A> \r\n",
            // Whole words, in any letters, and what can't be seen...
            "What is =D0=A3=D0=B4=D0=B0=D0=BB=D0=B8?\r\n",
            "=EF=BD=84=EF=BD=85=EF=BD=8C\r\n",
            "=F0=9F=87=A9=F0=9F=87=AA=F0=9F=87=AB\r\n",
            "Hi=E2=80=AE there\r\n",
            // Another encoding...
            "Gr=FC=DFe\r\n",
            "Grüße =E2=80=99\r\n",
            "It=E2=80=99s \r\nfine\r\n",
            "",
        ] {
            assert_eq!(certain_text(body.as_bytes()), None, "{body}");
        }
    }
}
