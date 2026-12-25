//! The form of a mail that a relaxed signature vouches for (RFC 6376, 3.4).
//!
//! Such a signature is made so that servers may change spaces on the way: any run of them counts as
//! one, and those at the end of a line as none. But a program that reads the mail can take an empty
//! line for something else than one with a space in it, and then the same signature stands for two
//! mails. So a mail also has to read the same in this form, which all of its variants share.

const FULL: usize = 8 * 1024;

/// Add a line of the head, with its name in small letters and nothing folded.
pub(super) fn add_line(text: &mut Vec<u8>, line: &[u8]) {
    let colon = line.iter().position(|byte| *byte == b':').unwrap_or(line.len());
    let (name, value) = line.split_at(colon);
    let mut words = value
        .get(1..)
        .unwrap_or_default()
        .split(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
        .filter(|word| !word.is_empty());

    text.extend(name.iter().map(u8::to_ascii_lowercase));
    text.push(b':');
    text.extend_from_slice(words.next().unwrap_or_default());

    for word in words {
        text.push(b' ');
        text.extend_from_slice(word);
    }

    text.extend_from_slice(b"\r\n");
}

/// Give this what comes after the head, piece by piece. Empty lines at its end don't count, there's
/// always one line break there, and a mail without text is nothing.
pub(super) fn body(text: &[u8], mut give: impl FnMut(&[u8])) {
    let mut ready = Vec::with_capacity(FULL + 2);
    let mut breaks = 0_usize;
    let mut is_space = false;
    let mut is_empty = true;
    let mut at = 0;

    while let Some(&byte) = text.get(at) {
        if text[at..].starts_with(b"\r\n") {
            breaks += 1;
            is_space = false;
            at += 2;
            continue;
        }

        at += 1;

        if matches!(byte, b' ' | b'\t') {
            is_space = true;
            continue;
        }

        // Only now is it certain that these aren't at the end...
        for _ in 0..std::mem::take(&mut breaks) {
            ready.extend_from_slice(b"\r\n");
            give_full(&mut ready, &mut give);
        }

        if std::mem::take(&mut is_space) {
            ready.push(b' ');
        }

        ready.push(byte);
        is_empty = false;
        give_full(&mut ready, &mut give);
    }

    if !is_empty {
        ready.extend_from_slice(b"\r\n");
    }

    give(&ready);
}

fn give_full(ready: &mut Vec<u8>, give: &mut impl FnMut(&[u8])) {
    if ready.len() >= FULL {
        give(ready);
        ready.clear();
    }
}

/// Text with every run of spaces as one, and none at the end of a line. Two are the same this way if
/// they only differ in what a relaxed signature lets through.
pub(super) fn squeezed(text: &[u8]) -> impl Iterator<Item = u8> {
    let is_space = |byte: &u8| matches!(byte, b' ' | b'\t');
    let mut bytes = text.iter().copied().peekable();

    std::iter::from_fn(move || {
        let byte = bytes.next()?;

        if !is_space(&byte) {
            return Some(byte);
        }

        while bytes.next_if(is_space).is_some() {}

        if matches!(bytes.peek(), None | Some(b'\r' | b'\n')) {
            bytes.next()
        } else {
            Some(b' ')
        }
    })
}
