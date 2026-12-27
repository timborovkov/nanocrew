//! The line to Nanocrew: one WebSocket that this computer opens, and opens again when it breaks.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, client_async_tls_with_config};

use crate::Trouble;
use crate::address::Address;
use crate::home::Home;
use crate::protocol::{FromComputer, GONE_AFTER_SECS, Hello, Keys, Meeting, Sealed, ToComputer, Why};

/// More than the longest part of a message.
const MOST_BYTES: usize = 128 * 1024;
/// How long it may take until both know who the other is.
const MEETS_WITHIN: Duration = Duration::from_secs(20);
const LONGEST_WAIT: Duration = Duration::from_secs(60);

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// A line on which both sides know each other.
pub struct Line {
    socket: Socket,
    sealed: Sealed,
}

impl Line {
    /// Open one, and find out who's there. A computer that has a code learns the server's key by that.
    pub async fn open(address: &Address, clear: Vec<u8>, meeting: Meeting) -> Result<(Self, Vec<u8>), Trouble> {
        timeout(MEETS_WITHIN, meet(address, clear, meeting))
            .await
            .map_err(|_| Trouble::new(format!("{address} takes too long to answer.")))?
    }

    pub async fn say(&mut self, message: &FromComputer) -> Result<(), Trouble> {
        for part in self.sealed.seal(message)? {
            send(&mut self.socket, part).await?;
        }

        Ok(())
    }

    /// Wait for what the server says. It may be dropped at any time without losing anything.
    pub async fn hear(&mut self) -> Result<ToComputer, Trouble> {
        loop {
            let part = timeout(Duration::from_secs(GONE_AFTER_SECS), receive(&mut self.socket))
                .await
                .map_err(|_| Trouble::new("Nanocrew went quiet."))??;

            if let Some(message) = self.sealed.open(&part)? {
                return Ok(message);
            }
        }
    }
}

async fn meet(address: &Address, clear: Vec<u8>, mut meeting: Meeting) -> Result<(Line, Vec<u8>), Trouble> {
    let stream = address.dial().await?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(MOST_BYTES))
        .max_frame_size(Some(MOST_BYTES));
    let (mut socket, _) = client_async_tls_with_config(address.line(), stream, Some(config), None)
        .await
        .map_err(|error| match error {
            Error::Http(answer) => Trouble::new(format!(
                "{address} answered with {}. Is that your Nanocrew, and is it up to date?",
                answer.status()
            )),
            error => Trouble::new(format!("{address} can't be reached: {error}")),
        })?;

    send(&mut socket, [clear, meeting.say()?].concat()).await?;
    meeting.hear(&receive(&mut socket).await?)?;

    if !meeting.is_done() {
        send(&mut socket, meeting.say()?).await?;
    }

    let server = meeting.their_key().ok_or(crate::protocol::Broken)?;
    let sealed = meeting.done()?;

    Ok((Line { socket, sealed }, server))
}

async fn send(socket: &mut Socket, part: Vec<u8>) -> Result<(), Trouble> {
    timeout(Duration::from_secs(GONE_AFTER_SECS), socket.send(Message::binary(part)))
        .await
        .map_err(|_| Trouble::new("Nanocrew went quiet."))?
        .map_err(broke)
}

async fn receive(socket: &mut Socket) -> Result<Vec<u8>, Trouble> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Binary(part))) => return Ok(part.to_vec()),
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            Some(Err(error)) => return Err(broke(error)),
            _ => return Err(Trouble::new("Nanocrew ended the connection.")),
        }
    }
}

fn broke(error: Error) -> Trouble {
    Trouble::new(format!("The connection broke: {error}"))
}

pub enum Event {
    Up,
    Said(ToComputer),
    Down(Trouble),
}

/// Keep a line open for as long as the program runs.
pub async fn keep(
    address: Address,
    keys: Keys,
    server: Vec<u8>,
    hello: Hello,
    home: Home,
    tell: UnboundedSender<Event>,
    mut to_say: UnboundedReceiver<FromComputer>,
) {
    let mut wait = Duration::from_secs(1);

    loop {
        let hello = Hello {
            paused: home.is_paused(),
            ..hello.clone()
        };
        let mut was_up = false;
        let trouble = follow(&address, &keys, &server, hello, &tell, &mut to_say, &mut was_up)
            .await
            .err()
            .unwrap_or_else(|| Trouble::new("Nanocrew said goodbye."));

        if tell.send(Event::Down(trouble)).is_err() {
            return;
        }

        if was_up {
            wait = Duration::from_secs(1);
        }

        sleep(wait).await;
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

async fn follow(
    address: &Address,
    keys: &Keys,
    server: &[u8],
    hello: Hello,
    tell: &UnboundedSender<Event>,
    to_say: &mut UnboundedReceiver<FromComputer>,
    was_up: &mut bool,
) -> Result<(), Trouble> {
    let (clear, meeting) = Meeting::connect(keys, server)?;
    let (mut line, _) = Line::open(address, clear, meeting).await?;

    // Meant for the line before. Nanocrew asks about everything it still wants to know...
    while to_say.try_recv().is_ok() {}

    line.say(&FromComputer::Hello(hello)).await?;

    loop {
        tokio::select! {
            said = line.hear() => {
                let said = said?;

                if said == ToComputer::Ping {
                    line.say(&FromComputer::Pong).await?;
                }

                if matches!(said, ToComputer::Welcome { .. }) {
                    *was_up = true;
                    let _ = tell.send(Event::Up);
                }

                let is_over = matches!(said, ToComputer::Goodbye { why: Why::Disconnected | Why::Replaced });
                let _ = tell.send(Event::Said(said));

                if is_over {
                    // The program ends now, and it shouldn't connect once more until then...
                    std::future::pending::<()>().await;
                }
            }
            message = to_say.recv() => match message {
                Some(message) => line.say(&message).await?,
                None => return Ok(()),
            },
        }
    }
}
