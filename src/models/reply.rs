use serde::{Deserialize, Serialize};

/// An earlier message that someone answers in one of theirs. See `actions::replies`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    /// Which message that is, by its key in the chat.
    pub key: String,
    /// The words in it that they picked, if they did.
    pub part: Option<String>,
    /// Where in their own text the answer to it begins. It goes on until the next one's. Counted in UTF-16, as
    /// browsers do.
    pub at: usize,
}
