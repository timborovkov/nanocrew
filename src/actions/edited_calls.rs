//! What the owner changed in a call before they said yes to it.
//!
//! It's kept with the card's calls, in the transaction that saves the answer, and used up in the one that uses
//! that. The nano's own call stays as it was, because providers want it back just like that.

use serde_json::Value;

use crate::models::{Finding, Reviewed};
use crate::services::approvals::Declared;
use crate::services::hidden::has_hidden;

/// As much as a nano may write in one of these.
const MAX_CHARS: usize = 20_000;

/// A text on a card as its owner wants it.
#[derive(Clone, Debug)]
pub struct Edit {
    pub call: String,
    /// Which of the call's arguments.
    pub field: String,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadEdit {
    /// The card doesn't ask about that call, or nobody may change that part of it.
    Locked,
    Empty,
    TooLong,
    /// It has characters that nobody sees.
    Hidden,
}

impl BadEdit {
    pub fn why(self) -> &'static str {
        match self {
            Self::Locked => "That part can’t be changed here. Deny it, and tell your nano what you want instead.",
            Self::Empty => "Write something first.",
            Self::TooLong => "That’s too long. It can have 20,000 characters.",
            Self::Hidden => "There are characters in it that nobody can see. Write that part again.",
        }
    }
}

/// Keep what the owner changed. Whatever an earlier answer left here goes, so it never counts for this one.
pub fn keep(reviewed: &mut [Reviewed], edits: &[Edit]) -> Result<(), BadEdit> {
    for item in reviewed.iter_mut() {
        item.edited.clear();
    }

    for edit in edits {
        let item = reviewed
            .iter_mut()
            .find(|item| item.call == edit.call && matches!(item.finding, Finding::Asked(_)))
            .ok_or(BadEdit::Locked)?;
        let is_open = Declared::editable(&item.tool).contains(&edit.field.as_str());
        let before = item.arguments[&edit.field].as_str().filter(|_| is_open);
        let before = before.ok_or(BadEdit::Locked)?;

        if edit.text.trim().is_empty() {
            return Err(BadEdit::Empty);
        }

        if edit.text.chars().count() > MAX_CHARS {
            return Err(BadEdit::TooLong);
        }

        if has_hidden(&edit.text) {
            return Err(BadEdit::Hidden);
        }

        // Otherwise it's a plain yes...
        if edit.text != before && item.edited.insert(edit.field.clone(), edit.text.clone()).is_some() {
            return Err(BadEdit::Locked);
        }
    }

    Ok(())
}

/// What a call runs with instead, if its owner changed something.
pub fn arguments(item: &Reviewed) -> Option<Value> {
    if item.edited.is_empty() {
        return None;
    }

    let mut arguments = item.arguments.clone();

    for (field, text) in &item.edited {
        arguments[field] = text.as_str().into();
    }

    Some(arguments)
}
