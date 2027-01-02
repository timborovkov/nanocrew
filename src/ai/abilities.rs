//! What a nano can use because of what its person set up.

use super::tools::coding::Coding;
use crate::models::{MailInbox, OwnComputer};

/// Looked up once for each run, in `actions::kit`. Without that, a nano has what needs no setting up.
#[derive(Clone)]
pub struct Abilities {
    /// Whether searches go anywhere for whoever it works for.
    pub can_search: bool,
    /// Whether whoever it works for picked a model that makes pictures.
    pub can_draw: bool,
    /// Whether HTML it makes may load libraries and fonts.
    pub loads_libraries: bool,
    pub has_logins: bool,
    /// Whether someone keeps a payment card here that it may use.
    pub has_cards: bool,
    /// Whether it can have a coding agent work, and where.
    pub coding: Coding,
    /// The computers of its owner's own that it may use now.
    pub own_computers: Vec<OwnComputer>,
    /// Whether it can go to meetings for whoever it works for.
    pub joins_meetings: bool,
    /// Whether there's something it heard for this person in a meeting or on the phone.
    pub has_heard: bool,
    /// Whether it can phone someone for whoever it works for.
    pub calls_people: bool,
    /// Where it reads what others mail to it, for whoever it works for, and its address while they can.
    pub mail: Option<(MailInbox, Option<String>)>,
    /// Whether it may write from there to people who never wrote to it.
    pub writes_mail: bool,
    /// Whether there's a work history to report to. See `actions::work_history`.
    pub has_history: bool,
}

impl Default for Abilities {
    fn default() -> Self {
        Self {
            can_search: true,
            can_draw: false,
            loads_libraries: true,
            has_logins: false,
            has_cards: false,
            coding: Coding::NotHere,
            own_computers: Vec::new(),
            joins_meetings: false,
            has_heard: false,
            calls_people: false,
            mail: None,
            writes_mail: false,
            has_history: false,
        }
    }
}

impl Abilities {
    /// What's left for whoever checks its work. That one only looks, so it gets nothing else that someone set up.
    pub(super) fn for_checker(&self) -> Self {
        Self {
            can_search: self.can_search,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checker_only_keeps_the_search() {
        let all = Abilities {
            can_search: false,
            can_draw: true,
            has_logins: true,
            has_cards: true,
            coding: Coding::Offline,
            joins_meetings: true,
            has_heard: true,
            calls_people: true,
            has_history: true,
            ..Abilities::default()
        };
        let left = all.for_checker();

        assert!(!left.can_search);
        assert!(matches!(left.coding, Coding::NotHere));
        assert!(
            ![
                left.can_draw,
                left.has_logins,
                left.has_cards,
                left.joins_meetings,
                left.has_heard,
                left.calls_people,
                left.has_history,
            ]
            .contains(&true)
        );
    }
}
