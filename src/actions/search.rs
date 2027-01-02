//! Finding something that was said, in every chat someone may open. See `chat_search` for how a nano looks in its own.
//!
//! An index names the messages that may have the words (the migration `search_all_chats` says what's in it). Each is
//! then put together as its chat shows it to this person, and only counts if the words are in that. So a search never
//! tells more than the chat does.

use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;

use laravel::ai::Role;
use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::actions::groups::{self, Face};
use crate::actions::replies;
use crate::actions::side_chats;
use crate::actions::spaces::{self, SpaceCard};
use crate::actions::transcripts::{Entry, Transcript};
use crate::models::{ChatId, Exchange, Group, GroupMessage, Nano, Person, SideChat, Trigger};
use crate::services::shown;

/// How many it shows at first, how many more each time, and at most.
pub const AT_ONCE: usize = 50;
const MAX_FOUND: usize = 500;

/// How many that may have the words it looks at in one go.
const CANDIDATES: u64 = 100;

/// How many of those it looks at in each kind of chat. Nearly all have the words, unless they're only in something
/// that no chat shows, such as the address of a link.
const MAX_LOOKED_AT: u64 = 3_000;

const MAX_QUERY_CHARS: usize = 200;
const MAX_WORDS: usize = 12;

/// How much of a message a result shows, and how much of that comes before the words, in characters.
const EXCERPT: usize = 220;
const BEFORE: usize = 60;

/// How many places in one message it compares to find the best excerpt.
const MAX_PLACES: usize = 200;

/// The index has parts of this many characters.
const PART: usize = 3;

/// The alphabets that have capitals and accents: Latin, Greek and Cyrillic.
const LETTERS: [RangeInclusive<char>; 3] = ['A'..='\u{24f}', '\u{370}'..='\u{52f}', '\u{1e00}'..='\u{1fff}'];

#[derive(Default, Serialize)]
pub struct Results {
    /// Newest first.
    found: Vec<Found>,
    /// The chats they're in.
    chats: Vec<Place>,
    /// How many to ask for to see more, if there are any.
    more: Option<usize>,
}

/// A message that has the words.
#[derive(Serialize)]
struct Found {
    /// The address of its chat.
    chat: String,
    /// Its key there.
    key: String,
    by: By,
    /// The part of it with the words.
    excerpt: Vec<Piece>,
    at: Timestamp,
}

/// Who wrote it, for whoever is looking.
#[derive(Serialize)]
#[serde(tag = "kind", content = "name", rename_all = "snake_case")]
enum By {
    You,
    Person(String),
    Nano(String),
    /// A mail from someone who doesn't use Nanocrew. Its first line says who.
    Mail,
}

#[derive(Debug, PartialEq, Serialize)]
struct Piece {
    text: String,
    /// Whether it's one of the words.
    hit: bool,
}

#[derive(Serialize)]
struct Place {
    path: String,
    name: String,
    /// The nano it's with, if it's another chat than its main one. That one goes by the nano's name.
    with: Option<String>,
    /// The space it's in, for someone who has several.
    space: Option<String>,
    archived: bool,
    /// The nano, or all that are in the group.
    faces: Vec<Face>,
    is_group: bool,
}

/// A chat that someone has with a nano.
struct Chat {
    /// As it is in this chat.
    nano: Nano,
    /// Which one it is, unless it's the main one.
    side: Option<SideChat>,
}

impl Chat {
    fn path(&self) -> String {
        match &self.side {
            Some(chat) => ChatId::Side(chat.id),
            None => ChatId::Nano(self.nano.id),
        }
        .path()
    }
}

#[derive(db::FromRow)]
struct Candidate {
    id: u64,
    conversation_id: String,
}

#[derive(db::FromRow)]
struct InGroup {
    id: u64,
}

/// The newest messages with all of these words, as many as `wanted`.
pub async fn search(person: impl Into<Person>, query: &str, wanted: usize) -> laravel::Result<Results> {
    let person = person.into();
    let words = Words::of(query);

    if words.0.is_empty() {
        return Ok(Results::default());
    }

    let wanted = wanted.clamp(AT_ONCE, MAX_FOUND);
    let spaces = spaces::of(person).await?;
    let space_ids: Vec<u64> = spaces.iter().map(|space| space.id).collect();
    let chats = chats_with(spaces::nanos_of(person).await?).await?;
    let groups = Group::query().filter(Group::space_id.is_in(space_ids)).get().await?;

    // One more than it shows says whether there are any...
    let mut found = in_nanos(person, &words, &chats, wanted + 1).await?;
    found.extend(in_groups(person, &words, &groups, wanted + 1).await?);
    found.sort_by_key(|found| std::cmp::Reverse(found.at));

    let more = (found.len() > wanted && wanted < MAX_FOUND).then(|| (wanted + AT_ONCE).min(MAX_FOUND));
    found.truncate(wanted);

    Ok(Results {
        chats: places(&found, chats, groups, &spaces).await?,
        found,
        more,
    })
}

/// All chats with these nanos that somebody wrote in.
async fn chats_with(nanos: Vec<Nano>) -> laravel::Result<Vec<Chat>> {
    let sides = side_chats::used_with(nanos.iter().map(|nano| nano.id).collect()).await?;
    let by_id: HashMap<u64, &Nano> = nanos.iter().map(|nano| (nano.id, nano)).collect();
    let mut chats: Vec<Chat> = sides
        .into_iter()
        .filter_map(|side| {
            let nano = Nano {
                conversation_id: side.conversation_id.clone(),
                ..(*by_id.get(&side.nano_id)?).clone()
            };

            Some(Chat { nano, side: Some(side) })
        })
        .collect();

    chats.extend(nanos.into_iter().map(|nano| Chat { nano, side: None }));

    Ok(chats)
}

async fn in_nanos(person: Person, words: &Words, chats: &[Chat], wanted: usize) -> laravel::Result<Vec<Found>> {
    // Only their own chats with people. What a nano reads in a group or hands to a subagent is in others...
    let by_chat: HashMap<&str, &Chat> = chats
        .iter()
        .map(|chat| (chat.nano.conversation_id.as_str(), chat))
        .collect();
    let chats = serde_json::to_string(&by_chat.keys().collect::<Vec<_>>())?;
    let pattern = words.to_look_for();
    let mut before = i64::MAX as u64;
    let mut looked_at = 0;
    let mut found = Vec::new();

    while found.len() < wanted && looked_at < MAX_LOOKED_AT {
        looked_at += CANDIDATES;
        let candidates: Vec<Candidate> = match words.in_index() {
            Some(parts) => {
                db::query!(
                    "SELECT messages.id, messages.conversation_id FROM chat_words
                    CROSS JOIN agent_conversation_messages AS messages ON messages.id = chat_words.rowid
                    WHERE chat_words MATCH {parts} AND chat_words.rowid < {before}
                    AND messages.conversation_id IN (SELECT value FROM json_each({chats}))
                    AND EXISTS (SELECT 1 FROM chat_texts WHERE id = chat_words.rowid AND words GLOB {pattern})
                    ORDER BY chat_words.rowid DESC LIMIT {CANDIDATES}"
                )
                .select_as()
                .await?
            }
            None => {
                db::query!(
                    "SELECT id, conversation_id FROM chat_texts
                    WHERE id < {before} AND conversation_id IN (SELECT value FROM json_each({chats}))
                    AND words GLOB {pattern}
                    ORDER BY id DESC LIMIT {CANDIDATES}"
                )
                .select_as()
                .await?
            }
        };
        let Some(oldest) = candidates.last() else { break };
        before = oldest.id;

        found.extend(said_in_nanos(person, words, &by_chat, &candidates).await?);
    }

    Ok(found)
}

/// Which of these messages have the words in what their chat shows to this person, newest first.
async fn said_in_nanos(
    person: Person,
    words: &Words,
    by_chat: &HashMap<&str, &Chat>,
    candidates: &[Candidate],
) -> laravel::Result<Vec<Found>> {
    let mut ids_in: HashMap<&str, Vec<u64>> = HashMap::new();

    for candidate in candidates {
        ids_in
            .entry(candidate.conversation_id.as_str())
            .or_default()
            .push(candidate.id);
    }

    let mut said = Vec::new();

    for (conversation_id, ids) in ids_in {
        let Some(chat) = by_chat.get(conversation_id) else {
            continue;
        };

        for (row, entry) in Transcript::said(&chat.nano, ids, person).await? {
            said.push((row, *chat, entry));
        }
    }

    said.sort_by_key(|(row, ..)| std::cmp::Reverse(*row));

    let exchange_ids: HashSet<u64> = said
        .iter()
        .filter_map(|(_, _, entry)| match entry {
            Entry::Said { exchange_id, .. } => *exchange_id,
            _ => None,
        })
        .collect();
    let exchanges: HashMap<u64, Exchange> = Exchange::query()
        .filter(Exchange::id.is_in(exchange_ids.into_iter().collect::<Vec<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|exchange| (exchange.id, exchange))
        .collect();

    Ok(said
        .into_iter()
        .filter_map(|(_, chat, entry)| in_entry(words, chat, entry, &exchanges))
        .collect())
}

/// The words in what a nano's chat shows, and who it says wrote them.
fn in_entry(words: &Words, chat: &Chat, entry: Entry, exchanges: &HashMap<u64, Exchange>) -> Option<Found> {
    let Entry::Said {
        key,
        by,
        writer,
        text,
        trigger,
        exchange_id,
        picked,
        at,
        ..
    } = entry
    else {
        return None;
    };

    let (by, text) = match (by, trigger) {
        (Role::Assistant, _) => (By::Nano(chat.nano.name.clone()), shown::text(&text)),
        // The chat takes these from the exchange itself. An answer that never came has no words of anyone...
        (_, Trigger::Request) => {
            let exchange = exchanges.get(&exchange_id?)?;

            (By::Nano(exchange.asker_name.clone()), shown::text(&exchange.request))
        }
        (_, Trigger::Answer) => {
            let exchange = exchanges.get(&exchange_id?)?;

            (
                By::Nano(exchange.asked_name.clone()),
                shown::text(exchange.answer.as_ref()?),
            )
        }
        (_, Trigger::Inbox) => (By::Mail, text),
        (_, trigger) if Trigger::WRITTEN.contains(&trigger) => {
            (writer.map_or(By::You, By::Person), picked.unwrap_or(text))
        }
        // The rest are notes that Nanocrew writes, and what routines are told...
        _ => return None,
    };

    Some(Found {
        chat: chat.path(),
        key,
        by,
        excerpt: words.excerpt(&text)?,
        at,
    })
}

async fn in_groups(person: Person, words: &Words, groups: &[Group], wanted: usize) -> laravel::Result<Vec<Found>> {
    let chats = serde_json::to_string(&groups.iter().map(|group| group.id).collect::<Vec<_>>())?;
    let pattern = words.to_look_for();
    let mut before = i64::MAX as u64;
    let mut looked_at = 0;
    let mut found = Vec::new();

    while found.len() < wanted && looked_at < MAX_LOOKED_AT {
        looked_at += CANDIDATES;
        let candidates: Vec<InGroup> = match words.in_index() {
            Some(parts) => {
                db::query!(
                    "SELECT messages.id FROM group_words
                    CROSS JOIN group_messages AS messages ON messages.id = group_words.rowid
                    WHERE group_words MATCH {parts} AND group_words.rowid < {before}
                    AND messages.group_id IN (SELECT value FROM json_each({chats}))
                    AND EXISTS (SELECT 1 FROM group_texts WHERE id = group_words.rowid AND words GLOB {pattern})
                    ORDER BY group_words.rowid DESC LIMIT {CANDIDATES}"
                )
                .select_as()
                .await?
            }
            None => {
                db::query!(
                    "SELECT id FROM group_texts
                    WHERE id < {before} AND group_id IN (SELECT value FROM json_each({chats}))
                    AND words GLOB {pattern}
                    ORDER BY id DESC LIMIT {CANDIDATES}"
                )
                .select_as()
                .await?
            }
        };
        let Some(oldest) = candidates.last() else { break };
        before = oldest.id;

        let messages = GroupMessage::query()
            .filter(GroupMessage::id.is_in(candidates.into_iter().map(|one| one.id).collect::<Vec<_>>()))
            .order_by(GroupMessage::id.desc())
            .get()
            .await?;
        let writers = groups::writers(&messages).await?;

        found.extend(messages.into_iter().filter_map(|message| {
            let by = match &message.author {
                Some(author) => By::Nano(author.clone()),
                None if message.is_theirs(person) => By::You,
                None => By::Person(writers.name(&message).to_owned()),
            };
            let text = match &message.author {
                Some(_) => shown::text(message.words()),
                None => message.words().to_owned(),
            };

            Some(Found {
                chat: format!("/groups/{}", message.group_id),
                key: replies::key_of_group_message(message.id),
                by,
                excerpt: words.excerpt(&text)?,
                at: message.created_at,
            })
        }));
    }

    Ok(found)
}

/// The chats these are in.
async fn places(
    found: &[Found],
    chats: Vec<Chat>,
    groups: Vec<Group>,
    spaces: &[SpaceCard],
) -> laravel::Result<Vec<Place>> {
    let shown: HashSet<&str> = found.iter().map(|found| found.chat.as_str()).collect();
    let space = |id: u64| {
        let space = spaces.iter().find(|space| space.id == id && spaces.len() > 1);

        space.map(|space| space.name.clone())
    };
    let groups: Vec<(String, Group)> = groups
        .into_iter()
        .map(|group| (format!("/groups/{}", group.id), group))
        .filter(|(path, _)| shown.contains(path.as_str()))
        .collect();
    let mut faces = groups::faces(groups.iter().map(|(_, group)| group.id).collect()).await?;

    let of_nanos = chats.into_iter().filter_map(|chat| {
        let path = chat.path();
        let Chat { nano, side } = chat;

        shown.contains(path.as_str()).then(|| Place {
            path,
            with: side.is_some().then(|| nano.name.clone()),
            name: side.map_or_else(|| nano.name.clone(), |side| side.title),
            space: space(nano.space_id),
            archived: nano.archived_at.is_some(),
            faces: vec![Face::from(nano)],
            is_group: false,
        })
    });
    let of_groups = groups.into_iter().map(|(path, group)| Place {
        path,
        name: group.name,
        with: None,
        space: space(group.space_id),
        archived: false,
        faces: faces.remove(&group.id).unwrap_or_default(),
        is_group: true,
    });

    Ok(of_nanos.chain(of_groups).collect())
}

/// What someone looks for. A message has to have all of it, in any order, also in the middle of other words.
struct Words(Vec<Word>);

struct Word {
    written: String,
    folded: String,
}

impl Words {
    fn of(query: &str) -> Self {
        let query: String = query
            .chars()
            .filter(|character| !character.is_control() || character.is_whitespace())
            .take(MAX_QUERY_CHARS)
            .collect();
        let words = query.split_whitespace().map(|word| Word {
            written: word.nfc().collect(),
            folded: word.chars().flat_map(folded).collect(),
        });

        Self(words.filter(|word| !word.folded.is_empty()).take(MAX_WORDS).collect())
    }

    /// How to ask the index, unless each of them is too short for it. It doesn't say where in a message a part is, so
    /// a few that it names have all the parts and not the words.
    fn in_index(&self) -> Option<String> {
        let parts: Vec<String> = self.0.iter().flat_map(Word::parts).collect();

        (!parts.is_empty()).then(|| parts.join(" AND "))
    }

    /// What to look for in the message itself, because the index doesn't have it: the longest of the short words, as a
    /// pattern with every way to write its letters. Anything goes without one.
    fn to_look_for(&self) -> String {
        let short = self.0.iter().filter(|word| word.parts().is_empty());
        let longest = short.max_by_key(|word| word.written.chars().count());
        let letters: String = longest
            .iter()
            .flat_map(|word| word.written.chars())
            .map(any_way)
            .collect();

        format!("*{letters}*")
    }

    /// The part of a text with the most of the words, if it has all of them.
    fn excerpt(&self, text: &str) -> Option<Vec<Piece>> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let Folded { text: folded, places } = Folded::of(&text);

        if !self.0.iter().all(|word| folded.contains(&word.folded)) {
            return None;
        }

        // Where they are in the text itself, which has other letters...
        let mut hits: Vec<(usize, usize, usize)> = Vec::new();

        for (index, word) in self.0.iter().enumerate() {
            hits.extend(folded.match_indices(&word.folded).map(|(start, found)| {
                let last = places[start + found.len() - 1];
                let length = text[last..].chars().next().map_or(0, char::len_utf8);

                (places[start], last + length, index)
            }));
        }

        hits.sort_unstable();

        let begins = |hit: usize| {
            let start = back(&text, hits[hit].0, BEFORE);

            (start, forward(&text, start, EXCERPT))
        };
        let held = |hit: &usize| {
            let (_, end) = begins(*hit);
            let words: HashSet<usize> = hits[*hit..]
                .iter()
                .take_while(|(_, until, _)| *until <= end)
                .map(|(.., word)| *word)
                .collect();

            // The first of them that are equal...
            (words.len(), std::cmp::Reverse(*hit))
        };
        let best = (0..hits.len().min(MAX_PLACES)).max_by_key(held)?;
        let (start, end) = begins(best);
        let mut pieces = Vec::new();
        let mut at = start;
        let mut add = |text: &str, hit: bool| {
            if !text.is_empty() {
                pieces.push(Piece {
                    text: text.to_owned(),
                    hit,
                });
            }
        };

        if start > 0 {
            add("…", false);
        }

        for (from, to, _) in hits {
            let (from, to) = (from.max(at), to.min(end));

            if from < to {
                add(&text[at..from], false);
                add(&text[from..to], true);
                at = to;
            }
        }

        add(&text[at..end], false);

        if end < text.len() {
            add("…", false);
        }

        Some(pieces)
    }
}

impl Word {
    /// As the index has it, where every ё is an е.
    fn to_ask(&self) -> String {
        self.written.replace('ё', "е").replace('Ё', "Е")
    }

    fn parts(&self) -> Vec<String> {
        let characters: Vec<char> = self.to_ask().chars().collect();

        characters
            .windows(PART)
            // The index leaves marks out, so this would be a part of fewer characters...
            .filter(|part| !part.iter().copied().any(is_mark))
            .map(|part| format!("\"{}\"", part.iter().collect::<String>().replace('"', "\"\"")))
            .collect()
    }
}

/// A text as it's compared, so neither capitals nor accents matter.
struct Folded {
    text: String,
    /// For each of its bytes, where the character it's from begins in the text itself.
    places: Vec<usize>,
}

impl Folded {
    fn of(text: &str) -> Self {
        let mut all = Self {
            text: String::with_capacity(text.len()),
            places: Vec::with_capacity(text.len()),
        };

        for (index, character) in text.char_indices() {
            all.text.extend(folded(character));
            all.places.resize(all.text.len(), index);
        }

        all
    }
}

/// `plain` in `lib/crew.ts` does the same for names.
fn folded(character: char) -> impl Iterator<Item = char> {
    character
        .to_lowercase()
        .nfkd()
        .filter(|character| !is_mark(*character))
        .map(|character| if character == 'ς' { 'σ' } else { character })
}

/// A letter for SQLite's `GLOB`, with its capital and accents.
fn any_way(character: char) -> String {
    let same: Vec<char> = folded(character).collect();

    if same.is_empty() {
        return String::new();
    }

    if !character.is_alphabetic() {
        // Some of these mean something in a pattern...
        return format!("[{character}]");
    }

    let others = LETTERS
        .into_iter()
        .flatten()
        .filter(|other| other.is_alphabetic() && folded(*other).eq(same.iter().copied()));

    format!("[{character}{}]", others.collect::<String>())
}

/// An accent on the letter before it. Other scripts have marks that make another word, so those stay.
fn is_mark(character: char) -> bool {
    matches!(character, '\u{300}'..='\u{36f}')
}

/// The start of a word at most this many characters before a place in a text, or that far back if it has none.
fn back(text: &str, place: usize, most: usize) -> usize {
    let start = text[..place]
        .char_indices()
        .rev()
        .take(most)
        .last()
        .map_or(place, |(index, _)| index);

    if start == 0 {
        return 0;
    }

    text[start..place].find(' ').map_or(start, |space| start + space + 1)
}

/// The place this many characters further on, or the end.
fn forward(text: &str, place: usize, most: usize) -> usize {
    text[place..]
        .char_indices()
        .nth(most)
        .map_or(text.len(), |(index, _)| place + index)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The excerpt, with brackets round the words.
    fn found(query: &str, text: &str) -> Option<String> {
        let pieces = Words::of(query).excerpt(text)?;
        let pieces = pieces.iter().map(|piece| match piece.hit {
            true => format!("[{}]", piece.text),
            false => piece.text.clone(),
        });

        Some(pieces.collect())
    }

    #[test]
    fn a_message_needs_all_the_words_in_any_order_and_writing() {
        for (query, text, expected) in [
            (
                "word code",
                "The code word is plum.",
                Some("The [code] [word] is plum."),
            ),
            ("ANGSTROM", "It's Ångström.", Some("It's [Ångström].")),
            ("ångström", "It's ANGSTROM.", Some("It's [ANGSTROM].")),
            ("еще", "Ещё раз", Some("[Ещё] раз")),
            ("λογοσ", "Ο ΛΌΓΟΣ, ο λόγος", Some("Ο [ΛΌΓΟΣ], ο [λόγος]")),
            ("天気", "明日の天気は晴れ", Some("明日の[天気]は晴れ")),
            ("121", "12121", Some("[121]21")),
            ("code pear", "The code word is plum.", None),
        ] {
            assert_eq!(found(query, text).as_deref(), expected, "{query}");
        }
    }

    #[test]
    fn a_long_message_shows_the_part_with_the_most_words() {
        let text = format!(
            "A plum. {} The ripe\nplum fell. {}",
            "Before it. ".repeat(40),
            "After. ".repeat(60)
        );
        let excerpt = found("plum ripe", &text).expect("an excerpt");

        assert!(excerpt.starts_with('…') && excerpt.ends_with('…'), "{excerpt}");
        assert!(excerpt.contains("The [ripe] [plum] fell."), "{excerpt}");
        assert!(excerpt.chars().count() < EXCERPT + 10, "{excerpt}");
    }

    #[test]
    fn what_someone_types_never_breaks_the_question() {
        for query in [
            "\"",
            "a\"b\"c",
            "NOT (",
            "50%",
            "_",
            "\\",
            "a\0b",
            "e\u{301}\u{301}\u{301}",
            "   ",
        ] {
            let words = Words::of(query);
            words.in_index();
            words.to_look_for();
            words.excerpt("Some text");
        }

        assert_eq!(
            Words::of("a\"bc").in_index().as_deref(),
            Some("\"a\"\"b\" AND \"\"\"bc\"")
        );
        assert_eq!(Words::of("ab c").in_index(), None);
        assert_eq!(Words::of("5*").to_look_for(), "*[5][*]*");
        assert_eq!(Words::of("[^").to_look_for(), "*[[][^]*");
        assert_eq!(Words::of("plum").to_look_for(), "**");

        let pattern = Words::of("plum áя c").to_look_for();
        assert!(pattern.starts_with("*[áAa") && pattern.ends_with("]*"), "{pattern}");
        assert!(
            ["À", "ạ", "Я"].iter().all(|letter| pattern.contains(letter)),
            "{pattern}"
        );
    }
}
