//! Text in quoted-printable whose own line in the head isn't signed.
//!
//! Phones send any text with a curly apostrophe or an umlaut like that, as one line of the head says.
//! Whoever passes a mail on can add that line to a text that was meant as it is. So a text only counts if
//! it makes no difference which of both it was: decoded, it has the same words, numbers and signs in the
//! same order, and only some letters are written properly.
//!
//! That's why so little may be encoded: letters with accents in a word whose other letters can be read
//! anyway, and signs and faces that say nothing by themselves. Everything else is refused, however common
//! it is, because decoding would show what nobody could read before (other scripts, fractions), or take
//! something away that was there (`=20` after a price, `=3D`, a line break next to a number).

use crate::services::hidden::has_hidden;

/// How long programs make a line at most, with the `=` at its end that says it goes on. Some rather break
/// it between two words, and then it's shorter.
const MAX_LINE: usize = 76;
const MIN_LINE: usize = 70;

/// Below this nobody would break it, however long the next word is.
const MIN_BROKEN: usize = 56;

/// How many encoded letters may be next to each other, such as in `größer` or `créée`.
const MAX_LETTERS: usize = 2;

/// What it says, if that's the same whether it's encoded or not.
pub(super) fn certain_text(body: &[u8]) -> Option<String> {
    let body = std::str::from_utf8(body).ok().filter(|body| body.is_ascii())?;
    let body = body.strip_suffix("\r\n").unwrap_or(body);
    let mut lines = body.split("\r\n").peekable();
    let mut text = Vec::with_capacity(body.len());
    // Where the line began that goes on, before any breaks...
    let mut start_of_line = 0;
    let mut is_broken = false;

    while let Some(line) = lines.next() {
        if line.len() > MAX_LINE || line.ends_with([' ', '\t']) {
            return None;
        }

        match line.strip_suffix('=') {
            Some(start) => {
                // After a quote the next line can be the sender's own again, so it can't be joined...
                let is_quote = if is_broken {
                    text[start_of_line..].trim_ascii_start().starts_with(b">")
                } else {
                    start.trim_start().starts_with('>')
                };

                if is_quote || !goes_on(start, lines.peek()?) {
                    return None;
                }

                decode(start, &mut text)?;
                is_broken = true;
            }
            None => {
                let is_space = line.strip_suffix("=20").filter(|line| ends_words(line));
                decode(is_space.unwrap_or(line), &mut text)?;
                text.extend_from_slice(if is_space.is_some() { b" \r\n" } else { b"\r\n" });

                // Only what's encoded in it shows that its breaks aren't someone's own signs...
                if is_broken && text[start_of_line..].is_ascii() {
                    return None;
                }

                (start_of_line, is_broken) = (text.len(), false);
            }
        }
    }

    let text = String::from_utf8(text).ok()?;

    (!text.is_ascii() && !has_hidden(&text.replace("\r\n", "\n")) && reads_the_same(&text)).then_some(text)
}

/// Only what isn't ASCII may be encoded. Nothing is lost if anything else isn't.
fn decode(line: &str, text: &mut Vec<u8>) -> Option<()> {
    let mut rest = line.as_bytes();

    while let Some((&byte, after)) = rest.split_first() {
        if byte != b'=' {
            text.push(byte);
            rest = after;
            continue;
        }

        let (digits, after) = after.split_at_checked(2)?;

        // Programs write them in capitals...
        if digits.iter().any(u8::is_ascii_lowercase) {
            return None;
        }

        let byte = u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?;

        if byte.is_ascii() {
            return None;
        }

        text.push(byte);
        rest = after;
    }

    Some(())
}

/// Whether a line that ends with `=` goes on in the next one, in a way that only a program breaks it, and
/// that joins nothing but words.
fn goes_on(start: &str, next: &str) -> bool {
    let next = next.strip_suffix('=').unwrap_or(next);
    let after_space = next.strip_prefix(' ');
    let first = after_space.unwrap_or(next).split(' ').next().unwrap_or_default();
    let length = start.len() + 1;

    // Before a number, or a mark that begins a line, it could be someone's own...
    if !is_words(first) {
        return false;
    }

    // Between two words...
    if let Some(start) = start.strip_suffix(' ') {
        return after_space.is_none()
            && length >= MIN_BROKEN
            && length + first.len() >= MIN_LINE
            && is_words(last_word(start));
    }

    // Or because there's no room for another letter, which takes more of it if it's encoded...
    let has_no_room = length == MAX_LINE || next.starts_with('=') && length > MAX_LINE - 6;

    has_no_room && is_words(last_word(start))
}

/// Whether words end here, so a `=20` after it can't be a number: it's neither an amount nor a formula.
fn ends_words(line: &str) -> bool {
    line.strip_suffix(['.', ',', '?']).is_some_and(|line| {
        let is_encoded = line.len() >= 3 && line.as_bytes()[line.len() - 3] == b'=';

        is_encoded || line.ends_with(|char: char| char.is_ascii_alphabetic())
    })
}

fn last_word(text: &str) -> &str {
    text.rsplit(' ').next().unwrap_or_default()
}

/// Whether it's one or more words with nothing else than common signs around them. Neither a number, a key,
/// a link nor a mark at the start of a line counts.
fn is_words(text: &str) -> bool {
    let mut has_letter = false;
    let mut was_small = false;
    let mut chars = text.chars();

    while let Some(char) = chars.next() {
        match char {
            '=' => {
                // What it stands for is checked later...
                chars.nth(1);
                has_letter = true;
                was_small = false;
            }
            'a'..='z' => (has_letter, was_small) = (true, true),
            // As in most keys...
            'A'..='Z' if was_small => return false,
            'A'..='Z' => has_letter = true,
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | '(' | ')' => was_small = false,
            _ => return false,
        }
    }

    has_letter
}

/// Whether everything that was encoded could be read before, or says nothing by itself.
fn reads_the_same(text: &str) -> bool {
    let is_known = |char: char| char.is_ascii() || is_accented(char) || is_common_sign(char);

    text.chars().all(is_known)
        && text
            .split(|char: char| !char.is_ascii_alphabetic() && !is_accented(char))
            .all(is_readable)
}

/// Whether a word can be read although some of its letters are encoded.
fn is_readable(word: &str) -> bool {
    // These are words, and can't be a part of any others...
    if ["à", "À", "è", "È", "é", "É"].contains(&word) {
        return true;
    }

    word.is_empty()
        || word.contains(|char: char| char.is_ascii())
            && word
                .split(|char: char| char.is_ascii())
                .all(|encoded| encoded.chars().count() <= MAX_LETTERS)
}

/// A letter that languages written like German, French or Polish have besides the usual ones. Some others
/// look just like a usual one, such as `ı`.
fn is_accented(char: char) -> bool {
    "ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÑÒÓÔÕÖØÙÚÛÜÝàáâãäåæçèéêëìíîïñòóôõöøùúûüýÿßẞŒœŸ".contains(char)
        || "ĄąĆćĘęŃńŚśŹźŻżČčĎďĚěŇňŘřŠšŤťŮůŽžŐőŰűȘșȚț".contains(char)
}

fn is_common_sign(char: char) -> bool {
    // Spaces that keep a line together, quotes, dashes and a few more. Some do say something, such as
    // `=C2=A3500`, which reads as £500. But nobody writes that and means something else...
    matches!(
        char,
        '\u{a0}' | '\u{202f}' | '«' | '»' | '‹' | '›' | '‘'..='‟' | '–' | '—' | '…' | '•' | '€' | '£' | '§' | '°'
    )
    // And the most common faces and hands...
        || matches!(char, '\u{1f600}'..='\u{1f64f}' | '\u{1f440}'..='\u{1f450}' | '\u{2764}' | '\u{fe0f}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_letters_are_written_another_way() {
        for (body, expected) in [
            ("It=E2=80=99s fine =F0=9F=98=80\r\n", "It’s fine \u{1f600}\r\n"),
            ("Gr=C3=B6=C3=9Fe,=20\r\nAda", "Größe, \r\nAda\r\n"),
            ("=C3=9Cber 5=E2=80=9310=C2=A0=E2=82=AC\r\n", "Über 5–10\u{a0}€\r\n"),
        ] {
            assert_eq!(certain_text(body.as_bytes()).as_deref(), Some(expected), "{body}");
        }

        for body in [
            // Nothing is encoded...
            "",
            "Hi\r\n",
            "a = b\r\n",
            // Someone's own numbers...
            "F=C3=BCr n !=20\r\n",
            "F=C3=BCr EUR 1,=20\r\n",
            "F=C3=BCr n=20\r\n",
            // Letters that look like others...
            "na=C4=B1ve\r\n",
            "=C5=BFa\r\n",
            // No program writes it like that...
            "=e2=80=99\r\n",
            "Gr=FC=DFe\r\n",
            "Grüße =E2=80=99\r\n",
            "It=E2=80=99s \r\nfine\r\n",
            "It=E2=80=99s=\r\n",
            "It=E2=80=99s =4\r\n",
            // Letters and line breaks that need no sign...
            "=E2=80=99 =44=65=6C=65=74=65\r\n",
            "=E2=80=99=0D=0A> \r\n",
            // What can't be seen...
            "Hi=E2=80=AE there\r\n",
        ] {
            assert_eq!(certain_text(body.as_bytes()), None, "{body}");
        }
    }

    #[test]
    fn a_long_line_only_goes_on_between_words() {
        let line = |end: &str| format!("{}{end}", &"a ab".repeat(20)[..MAX_LINE - end.len()]);

        for (end, next, goes_on) in [
            (" mie=", "ten, bitte", true),
            (" mieten=", " und", true),
            (" mieten=", " -5 EUR", false),
            (" mieten=", " 000 EUR", false),
            (" mieten=", " > dann", false),
            (" mieten=", "  dann", false),
            (" gro=", "=C3=9F", true),
            (" und =", "dann", true),
            (" (und =", "\"dann\"", true),
            (" EUR 10=", "000", false),
            (" EUR 10 =", "000", false),
            (" EUR =", "10", false),
            (" und =", "> dann", false),
            (" und =", "- 5", false),
            (" und  =", "dann", false),
            (" und =", " dann", false),
            (" aGVsbG=", " und", false),
            (" a/b=", "c", false),
            (" =", "", false),
        ] {
            let text = format!("{}\r\n{next} =C3=BCb\r\n", line(end));
            assert_eq!(certain_text(text.as_bytes()).is_some(), goes_on, "{text}");
        }

        // The one after a quote can be the sender's own...
        for start in ["> F=C3=BCr", "  >F=C3=BCr"] {
            let text = format!("{start}{} und =\r\nNo\r\n", &" ab".repeat(30)[..60]);
            assert_eq!(certain_text(text.as_bytes()), None, "{text}");
        }

        let text = format!("F=C3=BCr{} =\r\n{}\r\n", &" ab".repeat(30)[..30], "sehr".repeat(9));
        assert_eq!(certain_text(text.as_bytes()), None, "{text}");

        // Someone's own line is shorter, or happens to be as long...
        for length in [30, 60, 74] {
            let text = format!("{}mie=\r\nten f=C3=BCr\r\n", &" a".repeat(40)[..length - 4]);
            assert_eq!(certain_text(text.as_bytes()), None, "{text}");
        }
    }
}
