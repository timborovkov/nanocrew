//! Looking for what was said in a chat before, for a nano that only sees the latest part of it.
//!
//! It finds what people and nanos wrote, and never what tools returned. What was said by someone else, or when
//! something from outside was in sight, brings that in again, see `Found::sight`.

use laravel::db::{self, Json};
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::approvals::{self, Sight};
use crate::actions::groups;
use crate::models::{ChatId, GroupMessage, Nano, Person, Trigger};

/// How many it looks through at a time, and at most.
const AT_ONCE: u64 = 500;
const MAX_LOOKED_AT: u64 = 50_000;

const MAX_FOUND: usize = 10;

/// How much of each message comes back from a search, and when it's read.
const EXCERPT: usize = 600;
const MAX_TEXT: usize = 6_000;

/// How many messages before and after one can be read with it.
const AROUND: u64 = 6;

/// A message that someone or a nano wrote in this chat.
#[derive(Serialize)]
pub struct Found {
    pub id: u64,
    pub from: String,
    pub at: String,
    pub text: String,
    #[serde(skip)]
    source: Source,
    #[serde(skip)]
    written_at: Timestamp,
}

enum Source {
    /// Whether it's surely nothing but what the person said themselves.
    Person {
        is_own: bool,
    },
    Nano,
    Group {
        is_clean: bool,
    },
}

pub struct Matches {
    pub found: Vec<Found>,
    /// Where to go on, if there may be older ones.
    pub before: Option<u64>,
}

/// The newest messages with all of these words, older than `before` if that's given.
pub async fn search(nano: &Nano, person: Person, words: &str, before: Option<u64>) -> laravel::Result<Matches> {
    let words: Vec<_> = words.to_lowercase().split_whitespace().map(ToOwned::to_owned).collect();
    let chat = Chat::of(nano).await?;
    let mut before = before.unwrap_or(i64::MAX as u64);
    let mut found = Vec::new();

    for _ in 0..MAX_LOOKED_AT / AT_ONCE {
        let messages = chat.older_than(person, before, AT_ONCE).await?;
        let Some(oldest) = messages.last() else {
            return Ok(Matches { found, before: None });
        };
        before = oldest.id;

        for message in messages {
            let text = message.text.to_lowercase();

            if words.iter().all(|word| text.contains(word.as_str())) {
                let id = message.id;
                found.push(Found {
                    text: excerpt(&message.text, &words),
                    ..message
                });

                if found.len() == MAX_FOUND {
                    return Ok(Matches {
                        found,
                        before: Some(id),
                    });
                }
            }
        }
    }

    Ok(Matches {
        found,
        before: Some(before),
    })
}

/// A message with what was said right before and after it, from the oldest on.
pub async fn around(nano: &Nano, person: Person, id: u64) -> laravel::Result<Vec<Found>> {
    let chat = Chat::of(nano).await?;
    let mut messages = chat.older_than(person, id + 1, AROUND + 1).await?;
    messages.reverse();
    messages.extend(chat.newer_than(person, id, AROUND).await?);

    for message in &mut messages {
        if message.text.chars().count() > MAX_TEXT {
            message.text = message.text.chars().take(MAX_TEXT).chain(" […]".chars()).collect();
        }
    }

    Ok(messages)
}

impl Found {
    /// What was in sight when it was written, so what else may be in it.
    pub async fn sight(&self, nano: &Nano) -> laravel::Result<Sight> {
        let outside = match self.source {
            Source::Person { is_own } => !is_own,
            Source::Group { is_clean } => !is_clean,
            Source::Nano => return approvals::sight_of(nano, self.id, self.written_at).await,
        };

        Ok(Sight {
            outside,
            ..Sight::default()
        })
    }
}

const CLICKED: &str = "your owner, who clicked this option that you or another nano wrote";

enum Chat<'a> {
    Own(&'a Nano),
    Group(u64),
}

#[derive(db::FromRow)]
struct Row {
    id: u64,
    role: String,
    content: String,
    created_at: Timestamp,
    /// What they typed, or the option they clicked, which a nano wrote.
    prompt: Option<String>,
    clicked: bool,
    /// Whether that option may repeat something from outside.
    clicked_outside: bool,
    trigger: Option<Trigger>,
    forwarded: Option<bool>,
    user_id: Option<u64>,
    name: Option<String>,
}

impl<'a> Chat<'a> {
    async fn of(nano: &'a Nano) -> laravel::Result<Self> {
        Ok(match groups::chat_of(nano).await? {
            ChatId::Group(id) => Self::Group(id),
            ChatId::Nano(_) | ChatId::Side(_) | ChatId::Subagent(_) | ChatId::Guest(_) => Self::Own(nano),
        })
    }

    async fn older_than(&self, person: Person, before: u64, most: u64) -> laravel::Result<Vec<Found>> {
        self.read(person, 0, before, most, true).await
    }

    async fn newer_than(&self, person: Person, after: u64, most: u64) -> laravel::Result<Vec<Found>> {
        self.read(person, after, i64::MAX as u64, most, false).await
    }

    async fn read(
        &self,
        person: Person,
        after: u64,
        before: u64,
        most: u64,
        newest_first: bool,
    ) -> laravel::Result<Vec<Found>> {
        match self {
            Self::Own(nano) => {
                let conversation_id = nano.conversation_id.as_str();
                let direction: i64 = if newest_first { -1 } else { 1 };
                let written = serde_json::to_string(&Trigger::WRITTEN)?;
                // What only started or went on with a run was said by nobody, and quiet runs told nobody...
                let rows: Vec<Row> = db::query!(
                    "SELECT messages.id, messages.role, messages.content, messages.created_at,
                        COALESCE(runs.picked, runs.prompt) AS prompt, runs.picked IS NOT NULL AS clicked,
                        runs.picked IS NOT NULL AND (questions.id IS NULL OR questions.mark IS NOT NULL) AS clicked_outside,
                        runs.trigger, runs.forwarded,
                        COALESCE(runs.user_id, json_extract(messages.meta, '$.user_id')) AS user_id, users.name
                    FROM agent_conversation_messages AS messages
                    LEFT JOIN runs ON runs.id = json_extract(messages.meta, '$.run_id')
                    LEFT JOIN questions ON questions.id = runs.question_id
                    LEFT JOIN users ON users.id = COALESCE(runs.user_id, json_extract(messages.meta, '$.user_id'))
                    WHERE messages.conversation_id = {conversation_id}
                        AND messages.id > {after} AND messages.id < {before} AND (messages.content != '' OR runs.picked IS NOT NULL)
                        AND json_extract(messages.meta, '$.quiet') IS NULL
                        AND (messages.role = 'assistant' OR (messages.role = 'user' AND (
                            json_extract(messages.meta, '$.trigger') IS NULL
                            OR json_extract(messages.meta, '$.trigger') IN (SELECT value FROM json_each({written}))
                        )))
                    ORDER BY messages.id * {direction} LIMIT {most}"
                )
                .select_as()
                .await?;

                Ok(rows
                    .into_iter()
                    .filter(|row| !groups::is_pass(&row.content))
                    .map(|row| row.found(person))
                    .collect())
            }
            Self::Group(id) => {
                let messages = GroupMessage::query()
                    .filter(GroupMessage::group_id.eq(*id))
                    .filter(GroupMessage::id.gt(after))
                    .filter(GroupMessage::id.lt(before));
                let messages = if newest_first {
                    messages.order_by(GroupMessage::id.desc())
                } else {
                    messages.order_by(GroupMessage::id.asc())
                };
                let messages = messages.limit(most).get().await?;

                Ok(messages.into_iter().map(|message| of_group(message, person)).collect())
            }
        }
    }
}

impl Row {
    fn found(self, person: Person) -> Found {
        let is_theirs = self.user_id == Some(person.id());
        let is_nanos = self.role == "assistant";
        let is_forwarded = self.forwarded == Some(true);
        let name = self.name.unwrap_or_else(|| "someone else".to_owned());

        Found {
            id: self.id,
            from: match (is_nanos, is_theirs, is_forwarded) {
                (true, true, _) => "you".to_owned(),
                (true, false, _) => format!("you, when you worked for {name}"),
                (false, true, false) if self.clicked => CLICKED.to_owned(),
                (false, true, false) if self.trigger == Some(Trigger::Artifact) => {
                    "an artifact, and your owner sent it".to_owned()
                }
                (false, true, false) => "your owner".to_owned(),
                (false, true, true) => "someone else, and your owner forwarded it".to_owned(),
                (false, false, _) => format!("{name}, who isn't your owner"),
            },
            at: shown(self.created_at),
            source: if is_nanos {
                Source::Nano
            } else {
                Source::Person {
                    is_own: is_theirs
                        && !is_forwarded
                        && !self.clicked_outside
                        && !self.trigger.is_some_and(Trigger::brings_outside),
                }
            },
            // What the model got may have more around it...
            text: if is_nanos {
                self.content
            } else {
                self.prompt.unwrap_or(self.content)
            },
            written_at: self.created_at,
        }
    }
}

fn of_group(message: GroupMessage, person: Person) -> Found {
    let is_theirs = message.is_theirs(person);
    let is_marked = message.mark.as_ref().is_some_and(|Json(mark)| !mark.is_empty());

    Found {
        id: message.id,
        from: match (&message.author, is_theirs) {
            (Some(author), _) => format!("{author}, a nano"),
            (None, true) if message.picked.is_some() => CLICKED.to_owned(),
            (None, true) if message.for_people => "your owner, only to the other people here".to_owned(),
            (None, true) => "your owner".to_owned(),
            (None, false) if message.for_people => {
                "someone else in this group, who isn't your owner, only to the other people here".to_owned()
            }
            (None, false) => "someone else in this group, who isn't your owner".to_owned(),
        },
        at: shown(message.created_at),
        text: message.words().to_owned(),
        source: Source::Group {
            is_clean: is_theirs && !is_marked,
        },
        written_at: message.created_at,
    }
}

fn shown(at: Timestamp) -> String {
    let at: String = at.to_string().chars().take(16).collect();

    format!("{} UTC", at.replace('T', " "))
}

/// The part of a text around the first of these words.
fn excerpt(text: &str, words: &[String]) -> String {
    let letters: Vec<char> = text.chars().collect();

    if letters.len() <= EXCERPT {
        return text.to_owned();
    }

    // Counted in the text itself, because small letters can be longer...
    let first = words
        .iter()
        .filter_map(|word| {
            let wanted: Vec<char> = word.chars().collect();

            letters.windows(wanted.len().max(1)).position(|part| {
                part.iter()
                    .flat_map(|letter| letter.to_lowercase())
                    .eq(wanted.iter().copied())
            })
        })
        .min()
        .unwrap_or_default();
    let start = first.saturating_sub(EXCERPT / 3).min(letters.len() - EXCERPT);
    let part: String = letters[start..start + EXCERPT].iter().collect();

    format!(
        "{}{part}{}",
        if start > 0 { "[…] " } else { "" },
        if start + EXCERPT < letters.len() { " […]" } else { "" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_excerpt_is_around_the_words() {
        let text = format!(
            "{}The Übersicht is on the desk.{}",
            "a ".repeat(2_000),
            " b".repeat(2_000)
        );
        let part = excerpt(&text, &["desk".to_owned(), "übersicht".to_owned()]);

        assert!(part.contains("Übersicht is on the desk") && part.starts_with("[…] ") && part.ends_with(" […]"));
        assert!(part.chars().count() < EXCERPT + 20);
        assert_eq!(excerpt("short", &["x".to_owned()]), "short");
    }
}
