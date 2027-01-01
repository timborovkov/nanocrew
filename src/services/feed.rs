use laravel::container::singleton;
use serde::Serialize;
use tokio::select;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::broadcast::{self, Receiver, Sender};

use crate::actions::transcripts::Draft;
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
