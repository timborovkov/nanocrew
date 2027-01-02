use serde::{Deserialize, Serialize};

/// What someone wrote about the changed lines of a pull request, in one message. The message has their words, and
/// this what each of them is about. See `actions::pull_comments`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullComments {
    /// The `PullRequest`, which may be gone by now.
    pub pull_id: u64,
    pub address: String,
    pub repository: String,
    pub number: u32,
    pub all: Vec<PullComment>,
}

/// The lines that one of them is about. They're a stranger's words, and the only ones of a pull request that are
/// ever saved, because someone sent them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullComment {
    pub path: String,
    /// The commit they saw these lines at.
    pub commit: String,
    /// The first and the last one, as the file has them at that commit. None if all of them went away.
    pub lines: Option<(u32, u32)>,
    /// The same for those that went away, with the numbers they had before.
    pub removed: Option<(u32, u32)>,
    /// The lines as in a patch, each after a `+`, a `-` or a space.
    pub code: String,
    /// Whether there are more of them than `code` has.
    pub is_cut: bool,
    /// Where in the message the words about these begin. They go on until the next one's. Counted in UTF-16, as
    /// browsers do.
    pub at: usize,
}
