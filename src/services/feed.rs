use std::collections::HashMap;

use laravel::container::singleton;
use serde::Serialize;
use tokio::select;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::broadcast::{self, Receiver, Sender};

use crate::actions::transcripts::{Draft, ToolUse};
use crate::actions::{computers, spaces};
use crate::models::{Nano, Person};
use crate::services::sandbox::Sandbox;

const BUFFERED_EVENTS: usize = 256;

/// Tells open browser tabs what the nanos they show are doing.
pub struct Feed {
    sender: Sender<Envelope>,
}

#[derive(Debug, Clone)]
pub struct Envelope {
    pub audience: Audience,
    pub event: FeedEvent,
}

/// Who hears about something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// Everyone in this space.
    Space(u64),
    Person(Person),
    /// One `PageGuest`, who follows with `actions::guests` and not with `follow`.
    Guest(u64),
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FeedEvent {
    /// The page has just connected, or missed something, so it should read everything again.
    Connected,
    /// Something was saved, so the page should read it again. Carries no data of its own.
    Changed { nano_id: u64 },
    /// Something was saved that isn't about one nano.
    SharedChanged,
    /// A list was made, changed or deleted, or something in it was.
    ListChanged { list_id: u64 },
    /// A page has another version, so what it shows of lists may be others.
    PageChanged { page_id: u64 },
    /// An HTML artifact saved something, or something went wrong in it. For what's only one person's, just they
    /// hear it.
    ArtifactDataChanged { page_id: u64 },
    /// Who from outside may open an artifact is different now, so open pages of guests look again at what they may.
    GuestsChanged { page_id: u64 },
    /// A guest wrote to the nano that made an artifact, or it got further with that. Only the guest and whoever
    /// pays for it hear this.
    GuestChatChanged { page_id: u64 },
    /// Someone commented on an artifact, or a comment there is done or gone.
    CommentsChanged { page_id: u64 },
    /// Something on a space's board changed.
    TasksChanged { space_id: u64 },
    /// The spaces this person is in are others now.
    Moved,
    /// They logged out somewhere, or everywhere else. What's open there has to end.
    LoggedOut,
    /// What a nano is writing right now, before it's saved.
    Draft {
        nano_id: u64,
        /// The group it writes in, or None for its own chat.
        group_id: Option<u64>,
        /// Its subagent that writes it, or None for the nano itself.
        subagent_id: Option<u64>,
        draft: Draft,
    },
    /// What came to the last one that was sent, for a page that puts them together.
    DraftAdded {
        nano_id: u64,
        group_id: Option<u64>,
        subagent_id: Option<u64>,
        /// The version this adds to.
        after: u64,
        version: u64,
        text: String,
        /// The calls that are new or changed, by their place.
        tools: Vec<(usize, ToolUse)>,
    },
}

/// What one open page was sent of each draft. A draft has all of a step so far and comes many times a second, so
/// after the first only what's new goes out.
#[derive(Default)]
pub struct Additions(HashMap<(u64, Option<u64>, Option<u64>), Sent>);

struct Sent {
    version: u64,
    run_id: Option<u64>,
    text: String,
    tools: Vec<String>,
}

impl Additions {
    pub fn shorten(&mut self, event: FeedEvent) -> laravel::Result<FeedEvent> {
        let FeedEvent::Draft {
            nano_id,
            group_id,
            subagent_id,
            draft,
        } = event
        else {
            return Ok(event);
        };
        let now = Sent {
            version: draft.version,
            run_id: draft.run_id,
            text: draft.text.clone(),
            tools: draft
                .tools
                .iter()
                .map(serde_json::to_string)
                .collect::<Result<_, _>>()?,
        };
        let added = self
            .0
            .get(&(nano_id, group_id, subagent_id))
            .filter(|before| before.run_id == now.run_id && before.tools.len() <= now.tools.len())
            .and_then(|before| Some((before, now.text.strip_prefix(before.text.as_str())?)))
            .map(|(before, text)| FeedEvent::DraftAdded {
                nano_id,
                group_id,
                subagent_id,
                after: before.version,
                version: now.version,
                text: text.to_owned(),
                tools: draft
                    .tools
                    .iter()
                    .enumerate()
                    .filter(|(place, _)| before.tools.get(*place) != now.tools.get(*place))
                    .map(|(place, tool)| (place, tool.clone()))
                    .collect(),
            });
        self.0.insert((nano_id, group_id, subagent_id), now);

        Ok(added.unwrap_or(FeedEvent::Draft {
            nano_id,
            group_id,
            subagent_id,
            draft,
        }))
    }
}

impl Feed {
    pub fn publish(&self, audience: Audience, event: FeedEvent) {
        // Nobody listening is fine, because pages read everything again when they connect...
        let _ = self.sender.send(Envelope { audience, event });
    }

    /// Something about a nano changed, for everyone in its space.
    pub fn changed(&self, nano: &Nano) {
        self.publish(Audience::Space(nano.space_id), FeedEvent::Changed { nano_id: nano.id });
    }

    /// Something about a nano changed that's only this person's.
    pub fn changed_for(&self, nano: &Nano, person: impl Into<Person>) {
        self.publish(Audience::Person(person.into()), FeedEvent::Changed { nano_id: nano.id });
    }

    /// Something that a whole space shares changed.
    pub fn space_changed(&self, space_id: u64) {
        self.publish(Audience::Space(space_id), FeedEvent::SharedChanged);
    }

    /// Only what shows this list has to read it again.
    pub fn list_changed(&self, space_id: u64, list_id: u64) {
        self.publish(Audience::Space(space_id), FeedEvent::ListChanged { list_id });
    }

    pub fn page_changed(&self, space_id: u64, page_id: u64) {
        self.publish(Audience::Space(space_id), FeedEvent::PageChanged { page_id });
    }

    pub fn guests_changed(&self, space_id: u64, page_id: u64) {
        self.publish(Audience::Space(space_id), FeedEvent::GuestsChanged { page_id });
    }

    /// What one guest and a nano say to each other. Nobody else in the space hears that there's anything.
    pub fn guest_chat_changed(&self, guest_id: u64, page_id: u64, payer: Person) {
        for audience in [Audience::Guest(guest_id), Audience::Person(payer)] {
            self.publish(audience, FeedEvent::GuestChatChanged { page_id });
        }
    }

    /// Only an open board has to read it again.
    pub fn tasks_changed(&self, space_id: u64) {
        self.publish(Audience::Space(space_id), FeedEvent::TasksChanged { space_id });
    }

    /// Something changed that's only this person's.
    pub fn person_changed(&self, person: impl Into<Person>) {
        self.publish(Audience::Person(person.into()), FeedEvent::SharedChanged);
    }

    /// Someone joined or left a space. Their open streams look again at what they may hear.
    pub fn moved(&self, person: impl Into<Person>) {
        self.publish(Audience::Person(person.into()), FeedEvent::Moved);
    }

    pub fn subscribe(&self) -> Receiver<Envelope> {
        self.sender.subscribe()
    }

    /// Follow everything one person may hear.
    pub async fn follow(&self, person: impl Into<Person>) -> laravel::Result<Following> {
        let person = person.into();
        let events = self.subscribe();

        Ok(Following {
            person,
            // After subscribing, so nobody is removed in between without this hearing of it...
            spaces: space_ids(person).await?,
            events,
            starts: laravel::resolve::<Sandbox>().await?.starts(),
        })
    }
}

/// What one open page hears.
pub struct Following {
    person: Person,
    spaces: Vec<u64>,
    events: Receiver<Envelope>,
    /// The name of each computer that begins to start, or is done with it.
    starts: Receiver<String>,
}

impl Following {
    /// The next event for this person, or nothing once the feed is over.
    pub async fn next(&mut self) -> laravel::Result<Option<FeedEvent>> {
        loop {
            let received = select! {
                // First, because one of these may say that they left the space a computer is in...
                biased;
                received = self.events.recv() => received,
                started = self.starts.recv() => match started {
                    Ok(name) => match computers::starting_changed(&name, &self.spaces).await? {
                        Some(event) => return Ok(Some(event)),
                        None => continue,
                    },
                    Err(error) => Err(error),
                },
            };
            let Envelope { audience, event } = match received {
                Ok(envelope) => envelope,
                // This page fell behind, and may have missed that its person left a space...
                Err(RecvError::Lagged(_)) => {
                    self.spaces = space_ids(self.person).await?;
                    return Ok(Some(FeedEvent::Connected));
                }
                Err(RecvError::Closed) => return Ok(None),
            };
            let is_theirs = match audience {
                Audience::Space(id) => self.spaces.contains(&id),
                Audience::Person(person) => person == self.person,
                Audience::Guest(_) => false,
            };

            if !is_theirs {
                continue;
            }

            // Before anything later is passed on, because drafts carry what a nano writes...
            if matches!(event, FeedEvent::Moved) {
                self.spaces = space_ids(self.person).await?;
            }

            return Ok(Some(match event {
                FeedEvent::Draft {
                    nano_id,
                    group_id,
                    subagent_id,
                    draft,
                } => FeedEvent::Draft {
                    nano_id,
                    group_id,
                    subagent_id,
                    draft: draft.seen_by(self.person),
                },
                event => event,
            }));
        }
    }
}

async fn space_ids(person: Person) -> laravel::Result<Vec<u64>> {
    Ok(spaces::of(person).await?.into_iter().map(|space| space.id).collect())
}

#[singleton]
async fn feed() -> laravel::Result<Feed> {
    let (sender, _) = broadcast::channel(BUFFERED_EVENTS);

    Ok(Feed { sender })
}
