//! What's being read aloud right now. Each piece is made once, however often a browser asks for it, and
//! is gone from memory soon after.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use futures_util::{Stream, stream};
use tokio::sync::watch;

use super::{Failure, Turn, Turns};

/// How long a pause can be. After that, nothing of it is kept.
const KEPT: Duration = Duration::from_secs(10 * 60);
/// More than one device can read at a time, but nobody listens to many.
const MAX_EACH: usize = 4;
/// How many pieces a provider reads for one person at the same time.
const MAX_PIECES: usize = 4;

/// How a sound is written down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mp3,
    Ogg,
    Flac,
    Aac,
    /// A finished file, with what it is at its start.
    Wav,
    /// Only the samples: 16 bits each, for one speaker. A browser needs to be told, so it gets a start.
    Samples {
        rate: u32,
    },
}

impl Kind {
    pub fn mime(self) -> &'static str {
        match self {
            Self::Mp3 => "audio/mpeg",
            Self::Ogg => "audio/ogg",
            Self::Flac => "audio/flac",
            Self::Aac => "audio/aac",
            Self::Wav | Self::Samples { .. } => "audio/wav",
        }
    }

    /// What comes before the sound itself. While it isn't finished, nobody knows its length.
    fn start(self, length: Option<usize>) -> Vec<u8> {
        let Self::Samples { rate } = self else {
            return Vec::new();
        };

        // Players take the largest length as "until it ends"...
        let length = length
            .and_then(|length| u32::try_from(length).ok())
            .unwrap_or(u32::MAX - 36);
        let mut start = Vec::with_capacity(44);

        start.extend_from_slice(b"RIFF");
        start.extend_from_slice(&length.saturating_add(36).to_le_bytes());
        start.extend_from_slice(b"WAVEfmt ");
        start.extend_from_slice(&16_u32.to_le_bytes());
        start.extend_from_slice(&1_u16.to_le_bytes());
        start.extend_from_slice(&1_u16.to_le_bytes());
        start.extend_from_slice(&rate.to_le_bytes());
        start.extend_from_slice(&(rate * 2).to_le_bytes());
        start.extend_from_slice(&2_u16.to_le_bytes());
        start.extend_from_slice(&16_u16.to_le_bytes());
        start.extend_from_slice(b"data");
        start.extend_from_slice(&length.to_le_bytes());

        start
    }
}

/// A sound that may still be on its way. Whoever makes it writes, and any number can read along.
pub struct Sound {
    state: watch::Sender<State>,
}

#[derive(Default)]
struct State {
    kind: Option<Kind>,
    chunks: Vec<Bytes>,
    /// How it ended, once it has.
    end: Option<Result<(), Failure>>,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            state: watch::Sender::new(State::default()),
        }
    }
}

impl Sound {
    pub fn begin(&self, kind: Kind) {
        self.state.send_modify(|state| state.kind = Some(kind));
    }

    pub fn push(&self, chunk: Bytes) {
        self.state.send_modify(|state| state.chunks.push(chunk));
    }

    pub fn finish(&self, end: Result<(), Failure>) {
        self.state.send_modify(|state| state.end = Some(end));
    }

    pub fn length(&self) -> usize {
        self.state.borrow().chunks.iter().map(Bytes::len).sum()
    }

    pub fn is_finished(&self) -> bool {
        self.state.borrow().end.is_some()
    }

    /// Wait until there's something to hear, or for why there won't be.
    pub async fn started(&self) -> Result<Kind, Failure> {
        let mut state = self.state.subscribe();
        let state = state
            .wait_for(|state| !state.chunks.is_empty() || state.end.is_some())
            .await
            .map_err(|_| broke_off())?;

        match (&state.end, state.kind) {
            (Some(Err(failure)), _) => Err(failure.clone()),
            (_, Some(kind)) => Ok(kind),
            _ => Err(broke_off()),
        }
    }

    /// All of it, once it's finished.
    pub async fn whole(&self) -> Result<(Kind, Vec<u8>), Failure> {
        let mut state = self.state.subscribe();
        let state = state
            .wait_for(|state| state.end.is_some())
            .await
            .map_err(|_| broke_off())?;

        if let Some(Err(failure)) = &state.end {
            return Err(failure.clone());
        }

        let kind = state.kind.ok_or_else(broke_off)?;
        let length = state.chunks.iter().map(Bytes::len).sum();
        let mut whole = kind.start(Some(length));

        for chunk in &state.chunks {
            whole.extend_from_slice(chunk);
        }

        Ok((kind, whole))
    }

    /// The sound as it comes in, from its start.
    pub fn stream(&self, kind: Kind) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static {
        let start = Bytes::from(kind.start(None));

        stream::unfold(
            (self.state.subscribe(), Some(start), 0),
            |(mut state, start, next)| async move {
                if let Some(start) = start.filter(|start| !start.is_empty()) {
                    return Some((Ok(start), (state, None, next)));
                }

                let chunk = {
                    let state = state
                        .wait_for(|state| state.chunks.len() > next || state.end.is_some())
                        .await
                        .ok()?;

                    match (state.chunks.get(next), &state.end) {
                        (Some(chunk), _) => Ok(chunk.clone()),
                        (None, Some(Err(failure))) => Err(std::io::Error::other(failure.reason.clone())),
                        (None, _) => return None,
                    }
                };

                // It stops asking after an error, so it's told once...
                Some((chunk, (state, None, next + 1)))
            },
        )
    }
}

fn broke_off() -> Failure {
    "Reading it aloud broke off. Try again.".to_owned().into()
}

/// One text that someone listens to.
pub struct Reading<Voice> {
    user_id: u64,
    /// What it's read with.
    pub voice: Voice,
    pieces: Vec<Piece>,
    asked: Mutex<Instant>,
}

struct Piece {
    text: String,
    sound: Mutex<Slot>,
}

#[derive(Default)]
enum Slot {
    #[default]
    Unread,
    Read(Arc<Sound>),
    /// They're past it. It would cost again.
    Gone,
}

/// A piece to read, or the sound of one that already is.
pub enum Next {
    /// Nobody has asked for it before, so it has to be made.
    New(String, Arc<Sound>),
    Known(Arc<Sound>),
}

impl<Voice> Reading<Voice> {
    pub fn new(user_id: u64, voice: Voice, pieces: Vec<String>) -> Self {
        Self {
            user_id,
            voice,
            pieces: pieces
                .into_iter()
                .map(|text| Piece {
                    text,
                    sound: Mutex::default(),
                })
                .collect(),
            asked: Mutex::new(Instant::now()),
        }
    }

    pub fn len(&self) -> usize {
        self.pieces.len()
    }

    /// The sound of a piece. Whoever gets a new one has to have it made. Only the next one can be new, so
    /// nobody has all of it made at once.
    pub fn piece(&self, index: usize) -> Option<Next> {
        let piece = self.pieces.get(index)?;
        let is_first = index
            .checked_sub(1)
            .is_none_or(|before| !matches!(*self.pieces[before].slot(), Slot::Unread));
        let mut slot = piece.slot();

        match &*slot {
            Slot::Read(sound) => Some(Next::Known(sound.clone())),
            Slot::Unread if is_first => {
                let new = Arc::new(Sound::default());
                *slot = Slot::Read(new.clone());

                Some(Next::New(piece.text.clone(), new))
            }
            Slot::Unread | Slot::Gone => None,
        }
    }

    /// Forget the sound of what they've heard, except the last piece, which a browser may ask for again.
    pub fn is_at(&self, index: usize) {
        for piece in self.pieces.iter().take(index.saturating_sub(1)) {
            *piece.slot() = Slot::Gone;
        }
    }

    fn asked(&self) -> Instant {
        *self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Piece {
    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.sound.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Everything that's being read, by an ID that nobody can guess.
pub struct Readings<Voice> {
    open: Arc<Mutex<Open<Voice>>>,
    turns: Turns,
}

type Open<Voice> = HashMap<String, Arc<Reading<Voice>>>;

impl<Voice> Default for Readings<Voice> {
    fn default() -> Self {
        Self {
            open: Arc::default(),
            turns: Turns::at_most(MAX_PIECES),
        }
    }
}

impl<Voice: Send + Sync + 'static> Readings<Voice> {
    /// Keep it until nobody has asked for it in a while.
    pub fn open(&self, reading: Reading<Voice>) -> String {
        let id = laravel::str::random(32);
        let mut open = lock(&self.open);

        let mut theirs: Vec<_> = open
            .iter()
            .filter(|(_, one)| one.user_id == reading.user_id)
            .map(|(id, one)| (one.asked(), id.clone()))
            .collect();
        theirs.sort_unstable();

        for (_, oldest) in theirs.iter().take((theirs.len() + 1).saturating_sub(MAX_EACH)) {
            open.remove(oldest);
        }

        open.insert(id.clone(), Arc::new(reading));
        self.forget_later(id.clone());

        id
    }

    fn forget_later(&self, id: String) {
        let open = Arc::downgrade(&self.open);

        tokio::spawn(async move {
            loop {
                let Some(left) = open.upgrade().and_then(|open| {
                    let mut open = lock(&open);
                    let left = KEPT.checked_sub(open.get(&id)?.asked().elapsed());

                    if left.is_none() {
                        open.remove(&id);
                    }

                    left
                }) else {
                    break;
                };

                tokio::time::sleep(left + Duration::from_secs(1)).await;
            }
        });
    }

    /// Only whoever started it can listen.
    pub fn find(&self, user_id: u64, id: &str) -> Option<Arc<Reading<Voice>>> {
        let open = lock(&self.open);
        let reading = open.get(id).filter(|reading| reading.user_id == user_id)?.clone();

        *reading.asked.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();

        Some(reading)
    }

    pub fn close(&self, user_id: u64, id: &str) {
        let mut open = lock(&self.open);

        if open.get(id).is_some_and(|reading| reading.user_id == user_id) {
            open.remove(id);
        }
    }

    /// Nothing if they have enough being read already.
    pub fn turn(&self, user_id: u64) -> Option<Turn> {
        self.turns.take(user_id)
    }
}

fn lock<Voice>(open: &Mutex<Open<Voice>>) -> MutexGuard<'_, Open<Voice>> {
    open.lock().unwrap_or_else(PoisonError::into_inner)
}
