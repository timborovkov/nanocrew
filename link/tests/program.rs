//! The whole program, with a pretend Nanocrew on the other end of the line.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use nanocrew_link::Trouble;
use nanocrew_link::address::Address;
use nanocrew_link::connect::connect;
use nanocrew_link::home::{Config, Home};
use nanocrew_link::journal::Journal;
use nanocrew_link::program::{self, Settings};
use nanocrew_link::protocol::{
    Broken, Code, FromComputer, Hello, Keys, Meeting, Opening, Report, Sealed, Start, State, ToComputer, Why,
};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{WebSocketStream, accept_async};

const PROGRAM: &str = env!("CARGO_BIN_EXE_nanocrew-link");

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Nanocrew {
    listener: TcpListener,
    keys: Keys,
}

impl Nanocrew {
    async fn new() -> Result<Self, Trouble> {
        Ok(Self {
            listener: TcpListener::bind("127.0.0.1:0").await?,
            keys: Keys::new()?,
        })
    }

    fn address(&self) -> Result<Address, Trouble> {
        Address::read(&format!("http://{}", self.listener.local_addr()?))
    }

    async fn accept(&self) -> Result<WebSocketStream<TcpStream>, Trouble> {
        let (stream, _) = timeout(Duration::from_secs(20), self.listener.accept())
            .await
            .map_err(|_| Trouble::new("nobody connected"))??;

        accept_async(stream)
            .await
            .map_err(|error| Trouble::new(error.to_string()))
    }

    /// Wait for the computer to connect, and let it in.
    async fn welcome(&self) -> Result<(Line, Hello), Trouble> {
        let mut socket = self.accept().await?;
        let first = part(&mut socket).await?;
        let Opening::Connects { rest } = Opening::read(&first)? else {
            return Err(Broken.into());
        };
        let mut meeting = Meeting::answer(&self.keys)?;
        meeting.hear(rest)?;
        send(&mut socket, meeting.say()?).await?;
        let mut line = Line {
            socket,
            sealed: meeting.done()?,
        };
        let FromComputer::Hello(hello) = line.hear().await? else {
            return Err(Broken.into());
        };
        line.say(ToComputer::Welcome { name: "Laptop".into() }).await?;
        assert!(matches!(line.hear().await?, FromComputer::Paused { .. }));

        Ok((line, hello))
    }

    /// Let a computer in with a code.
    async fn pair(&self, code: &Code) -> Result<Vec<u8>, Trouble> {
        let mut socket = self.accept().await?;
        let first = part(&mut socket).await?;
        let Opening::Pairs { rest, .. } = Opening::read(&first)? else {
            return Err(Broken.into());
        };
        let mut meeting = Meeting::answer_pairing(&self.keys, code)?;
        meeting.hear(rest)?;
        send(&mut socket, meeting.say()?).await?;
        meeting.hear(&part(&mut socket).await?)?;
        let key = meeting.their_key().ok_or(Broken)?;
        let mut line = Line {
            socket,
            sealed: meeting.done()?,
        };
        assert!(matches!(line.hear().await?, FromComputer::Hello(_)));
        line.say(ToComputer::Welcome { name: "Laptop".into() }).await?;

        Ok(key)
    }
}

struct Line {
    socket: WebSocketStream<TcpStream>,
    sealed: Sealed,
}

impl Line {
    async fn say(&mut self, message: ToComputer) -> Result<(), Trouble> {
        for part in self.sealed.seal(&message)? {
            send(&mut self.socket, part).await?;
        }

        Ok(())
    }

    async fn hear(&mut self) -> Result<FromComputer, Trouble> {
        loop {
            if let Some(message) = self.sealed.open(&part(&mut self.socket).await?)? {
                return Ok(message);
            }
        }
    }

    async fn report(&mut self) -> Result<Report, Trouble> {
        loop {
            if let FromComputer::Report(report) = self.hear().await? {
                return Ok(report);
            }
        }
    }

    async fn start(&mut self, number: &str, command: &str) -> Result<Report, Trouble> {
        self.say(ToComputer::Start(Start {
            number: number.into(),
            command: command.into(),
            folder: None,
            nano: "Ada".into(),
        }))
        .await?;

        self.report().await
    }

    async fn look(&mut self, number: &str) -> Result<Report, Trouble> {
        self.say(ToComputer::Look { number: number.into() }).await?;

        self.report().await
    }
}

async fn send(socket: &mut WebSocketStream<TcpStream>, part: Vec<u8>) -> Result<(), Trouble> {
    socket
        .send(Message::binary(part))
        .await
        .map_err(|error| Trouble::new(error.to_string()))
}

async fn part(socket: &mut WebSocketStream<TcpStream>) -> Result<Vec<u8>, Trouble> {
    match timeout(Duration::from_secs(20), socket.next()).await {
        Ok(Some(Ok(Message::Binary(part)))) => Ok(part.to_vec()),
        other => Err(Trouble::new(format!("no message, but {other:?}"))),
    }
}

/// A computer that's connected, in a folder of its own.
struct Computer {
    folder: PathBuf,
    home: Home,
}

impl Computer {
    fn new(nanocrew: &Nanocrew) -> Result<Self, Trouble> {
        let folder = std::env::temp_dir().join(format!("nanocrew-link-{}", Code::new()?.id));
        let home = Home::at(folder.join("own"))?;
        home.save(&Config::new(
            nanocrew.address()?.to_string(),
            "Laptop".into(),
            &Keys::new()?,
            &nanocrew.keys.public,
        ))?;

        Ok(Self { folder, home })
    }

    fn work(&self, alone_for: Duration) -> JoinHandle<Result<Why, Trouble>> {
        tokio::spawn(program::run(Settings {
            home: self.home.clone(),
            program: PROGRAM.into(),
            starts_in: self.folder.clone(),
            alone_for,
            notifies: false,
        }))
    }

    /// Wait for a command to write down the number of a program it started.
    async fn started(&self) -> Result<String, Trouble> {
        for _ in 0..100 {
            if let Ok(text) = fs::read_to_string(self.folder.join("pid"))
                && text.ends_with('\n')
            {
                return Ok(text.trim().to_owned());
            }

            sleep(Duration::from_millis(100)).await;
        }

        Err(Trouble::new("nothing started"))
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

const LONG: Duration = Duration::from_secs(120);
/// Starts something in the background, and goes on until it's stopped.
const GOES_ON: &str = "sleep 300 & echo $! > pid; echo started; wait";

fn runs(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

async fn ends(pid: &str) -> bool {
    for _ in 0..100 {
        if !runs(pid) {
            return true;
        }

        sleep(Duration::from_millis(100)).await;
    }

    false
}

#[tokio::test]
async fn a_code_connects_a_computer() -> Tested {
    let nanocrew = Nanocrew::new().await?;
    let computer = Computer::new(&nanocrew)?;
    let (code, address) = (Code::new()?, nanocrew.address()?);

    let (config, key) = tokio::join!(connect(&computer.home, &address, &code), nanocrew.pair(&code));

    assert_eq!(config?.name, "Laptop");
    let saved = computer.home.config()?.ok_or("nothing saved")?;
    assert_eq!(saved.keys()?.public, key?);
    assert_eq!(saved.server_key()?, nanocrew.keys.public);

    // Another code gets nowhere, and changes nothing...
    let another = Code::new()?;
    let (refused, _) = tokio::join!(connect(&computer.home, &address, &another), nanocrew.pair(&code));
    assert!(refused.is_err());
    assert_eq!(
        computer.home.config()?.ok_or("nothing saved")?.keys()?.public,
        saved.keys()?.public
    );

    Ok(())
}

#[tokio::test]
async fn a_command_runs_once_and_says_how_it_ended() -> Tested {
    let nanocrew = Nanocrew::new().await?;
    let computer = Computer::new(&nanocrew)?;
    let work = computer.work(LONG);
    let (mut line, _) = nanocrew.welcome().await?;

    let begun = line.start("one", "echo ran >> times; pwd; echo oh >&2; exit 3").await?;
    assert_eq!(begun.state, State::Running);
    let ended = line.report().await?;
    assert_eq!(ended.state, State::Ended(3));
    let folder = computer
        .folder
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("a name")?;
    assert!(
        ended.output.contains(folder) && ended.output.ends_with("oh\n"),
        "{}",
        ended.output
    );

    // The same number again only brings what's known...
    assert_eq!(line.start("one", "echo ran >> times").await?, ended);
    // One it said it doesn't know never starts, also if it was only late...
    assert_eq!(line.look("late").await?.state, State::Never);
    assert_eq!(line.start("late", "echo ran >> times").await?.state, State::Never);

    // ...also from a program that started again.
    work.abort();
    let _ = work.await;
    drop(line);
    computer.work(LONG);
    let (mut line, _) = nanocrew.welcome().await?;
    assert_eq!(line.start("one", "echo ran >> times").await?.state, State::Ended(3));
    assert_eq!(fs::read_to_string(computer.folder.join("times"))?, "ran\n");

    Ok(())
}

#[tokio::test]
async fn a_folder_that_is_not_there_starts_nothing() -> Tested {
    let nanocrew = Nanocrew::new().await?;
    let computer = Computer::new(&nanocrew)?;
    computer.work(LONG);
    let (mut line, _) = nanocrew.welcome().await?;

    line.say(ToComputer::Start(Start {
        number: "one".into(),
        command: "true".into(),
        folder: Some("~/nowhere".into()),
        nano: "Ada".into(),
    }))
    .await?;

    assert!(matches!(line.report().await?.state, State::Failed(why) if why.contains("nowhere")));

    Ok(())
}

#[tokio::test]
async fn stopping_ends_all_that_a_command_started() -> Tested {
    let nanocrew = Nanocrew::new().await?;
    let computer = Computer::new(&nanocrew)?;
    computer.work(LONG);
    let (mut line, _) = nanocrew.welcome().await?;

    line.start("one", GOES_ON).await?;
    let pid = computer.started().await?;
    assert!(runs(&pid));
    assert_eq!(line.look("one").await?.output, "started\n");

    line.say(ToComputer::Stop { number: "one".into() }).await?;
    assert_eq!(line.report().await?.state, State::Stopped);
    assert!(ends(&pid).await);

    Ok(())
}

#[tokio::test]
async fn commands_outlive_a_short_break_but_not_a_long_one() -> Tested {
    let nanocrew = Nanocrew::new().await?;
    let computer = Computer::new(&nanocrew)?;
    computer.work(Duration::from_secs(4));
    let (mut line, first) = nanocrew.welcome().await?;
    line.start("one", GOES_ON).await?;
    let pid = computer.started().await?;

    // It's back after a second...
    drop(line);
    let (mut line, again) = nanocrew.welcome().await?;
    assert_eq!(first.session, again.session);
    assert_eq!(line.look("one").await?.state, State::Running);

    drop(line);
    assert!(ends(&pid).await);
    let (mut line, _) = nanocrew.welcome().await?;
    assert_eq!(line.look("one").await?.state, State::CutOff);

    Ok(())
}

#[tokio::test]
async fn its_owner_can_stop_everything_there() -> Tested {
    let nanocrew = Nanocrew::new().await?;
    let computer = Computer::new(&nanocrew)?;
    computer.work(LONG);
    let (mut line, hello) = nanocrew.welcome().await?;
    assert!(!hello.paused);
    line.start("one", GOES_ON).await?;
    let pid = computer.started().await?;

    computer.home.pause()?;
    assert_eq!(line.hear().await?, FromComputer::Paused { paused: true });
    assert_eq!(line.report().await?.state, State::Stopped);
    assert!(ends(&pid).await);
    assert_eq!(line.start("two", "true").await?.state, State::Paused);

    computer.home.resume()?;
    assert_eq!(line.hear().await?, FromComputer::Paused { paused: false });
    assert_eq!(line.start("three", "true").await?.state, State::Running);

    Ok(())
}

#[tokio::test]
async fn a_disconnected_computer_forgets_its_key() -> Tested {
    let nanocrew = Nanocrew::new().await?;
    let computer = Computer::new(&nanocrew)?;
    let work = computer.work(LONG);
    let (mut line, _) = nanocrew.welcome().await?;
    line.start("one", GOES_ON).await?;
    let pid = computer.started().await?;

    line.say(ToComputer::Goodbye { why: Why::Disconnected }).await?;

    assert_eq!(work.await??, Why::Disconnected);
    assert!(ends(&pid).await);
    assert!(computer.home.config()?.is_none());

    Ok(())
}

#[tokio::test]
async fn what_runs_ends_when_the_program_is_killed() -> Tested {
    let nanocrew = Nanocrew::new().await?;
    let computer = Computer::new(&nanocrew)?;
    // As the program starts one, but this test holds the other end of the pipe...
    let mut guard = Command::new(PROGRAM)
        .args(["guard", GOES_ON])
        .current_dir(&computer.folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?;
    let pid = computer.started().await?;
    assert!(runs(&pid));

    drop(guard.stdin.take());
    assert!(ends(&pid).await);
    guard.wait()?;

    Ok(())
}

#[tokio::test]
async fn the_journal_knows_what_was_cut_off() -> Tested {
    let nanocrew = Nanocrew::new().await?;
    let computer = Computer::new(&nanocrew)?;
    let path = computer.home.log();
    let start = |number: &str| Start {
        number: number.into(),
        command: "make".into(),
        folder: None,
        nano: "Ada".into(),
    };
    let mut journal = Journal::open(&path)?;
    journal.begins(&start("one"))?;
    journal.begins(&start("two"))?;
    journal.is_over("two", &State::Ended(0))?;
    // It broke off in the middle of a line...
    fs::write(&path, [fs::read(&path)?, b"{\"time\":\"20".to_vec()].concat())?;

    let mut journal = Journal::open(&path)?;
    journal.begins(&start("three"))?;
    let journal = Journal::open(&path)?;
    assert_eq!(journal.became_of("one"), State::Lost);
    assert_eq!(journal.became_of("two"), State::Ended(0));
    assert_eq!(journal.became_of("three"), State::Lost);
    assert_eq!(journal.became_of("four"), State::Never);

    Ok(())
}
