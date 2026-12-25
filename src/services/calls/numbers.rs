//! Phone numbers, only as whole ones with their country. A short one, such as for emergencies, isn't one.

/// A number as Twilio wants it, or nothing if it isn't one.
pub fn read(text: &str) -> Option<String> {
    let plain: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '‑' | '–' | '(' | ')' | '.' | '/'))
        .collect();
    let digits = plain.strip_prefix('+').or_else(|| plain.strip_prefix("00"))?;
    let is_whole = (8..=15).contains(&digits.len())
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && !digits.starts_with('0');

    is_whole.then(|| format!("+{digits}"))
}

/// Beginnings of numbers, such as `+49 +43`, or the first thing that isn't one.
pub fn beginnings(text: &str) -> Result<Vec<String>, String> {
    text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';'))
        .filter(|part| !part.is_empty())
        .map(|part| {
            let digits = part.strip_prefix('+').unwrap_or(part);
            let is_one = (1..=15).contains(&digits.len())
                && digits.bytes().all(|byte| byte.is_ascii_digit())
                && !digits.starts_with('0');

            if is_one {
                Ok(format!("+{digits}"))
            } else {
                Err(part.to_owned())
            }
        })
        .collect()
}

/// Whether a number may be called. What's refused wins.
pub fn may_call(number: &str, allowed: &str, refused: &str) -> bool {
    let begins = |beginnings: &str| {
        beginnings
            .split_whitespace()
            .any(|beginning| number.starts_with(beginning))
    };

    begins(allowed) && !begins(refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_numbers_are_read() {
        for (text, expected) in [
            ("+49 (30) 1234-5678", Some("+493012345678")),
            ("0049 30 12345678", Some("+493012345678")),
            ("+1 415.555.0100", Some("+14155550100")),
            // No country, for emergencies, or not a number at all...
            ("030 12345678", None),
            ("112", None),
            ("+49112", None),
            ("+0301234567", None),
            ("+49 30 CALL ME", None),
            ("+49301234567;ext=1", None),
        ] {
            assert_eq!(read(text).as_deref(), expected, "{text}");
        }
    }

    #[test]
    fn what_is_refused_wins() {
        assert_eq!(beginnings("+49, 43"), Ok(vec!["+49".to_owned(), "+43".to_owned()]));
        assert_eq!(beginnings("+49 DE"), Err("DE".to_owned()));

        for (number, may) in [
            ("+493012345678", true),
            ("+499001234567", false),
            ("+14155550100", false),
        ] {
            assert_eq!(may_call(number, "+49 +43", "+49900"), may, "{number}");
        }

        assert!(!may_call("+493012345678", "", ""));
    }
}
