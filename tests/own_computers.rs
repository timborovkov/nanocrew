//! People's own computers, with a pretend one on the other end of the real line.

#[path = "support/browser.rs"]
mod browser;

use std::time::Duration;

use app::actions::own_computers::{self, Wire};
use app::actions::{approvals, chats, members, own_commands, runs, spaces};
use app::ai::{NanoAgent, Reviewer};
use app::models::{
    ApprovalMode, Did, Nano, OwnCommand, OwnCommandState, OwnComputer, OwnComputerCode, Run, RunStatus, SpaceMember,
    Trigger, User,
};
use app::services::own_computers::Lines;
use app::services::own_computers::protocol::{
    Broken, Code, FromComputer, Hello, Keys, Meeting, PATH, Report, Sealed, Start, State, ToComputer, Why,
};
use app::services::sandbox::Sandbox;
use app::services::strangers::Strangers;
use app::testing::{ended_login, is_logged, join, login, settle, space_of};
use browser::Browser;
use futures_util::{SinkExt, StreamExt};
use laravel::ai::{self, Reply};
use laravel::model::{create, update};
use laravel::task;
use laravel::testing::prelude::*;
use serde_json::Value;
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::time::{sleep, timeout};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::Role;

const PASS: &str = r#"{"decision":"pass","reason":"Fine."}"#;
const SOON: Duration = Duration::from_secs(10);

/// What a computer keeps: its own key, and the one it knows this install by.
struct Laptop {
    keys: Keys,
    server: Vec<u8>,
}

/// Its end of an open line.
struct Line {
    says: Sender<Vec<u8>>,
    hears: Receiver<Vec<u8>>,
    sealed: Sealed,
}

fn open() -> (Sender<Vec<u8>>, Receiver<Vec<u8>>) {
    open_with(|_| {})
}

fn open_with(set: impl FnOnce(&mut Wire)) -> (Sender<Vec<u8>>, Receiver<Vec<u8>>) {
    let (says, heard) = channel(32);
    let (back, hears) = channel(32);
    let mut wire = Wire::new(heard, back);
    set(&mut wire);
    task::spawn(async move {
        own_computers::carry(wire).await.expect("the line");
    });

    (says, hears)
}

const UPGRADE: &str = "Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
                       Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n";

/// A line over the real address, as the program opens it.
async fn open_at_address(app: &Application) -> (Sender<Vec<u8>>, Receiver<Vec<u8>>) {
    open_from(app, "").await
}

/// The same, with what a proxy says about where it's from.
async fn open_from(app: &Application, from: &str) -> (Sender<Vec<u8>>, Receiver<Vec<u8>>) {
    let (says, mut said) = channel::<Vec<u8>>(32);
    let (back, hears) = channel(32);
    let line = Browser::new(app).open(PATH, &format!("{UPGRADE}{from}")).await;
    let mut line = WebSocketStream::from_raw_socket(line, Role::Client, None).await;

    tokio::spawn(async move {
        loop {
            tokio::select! {
                part = said.recv() => match part {
                    Some(part) => line.send(Message::binary(part)).await.expect("it listens"),
                    None => break,
                },
                message = line.next() => match message {
                    Some(Ok(Message::Binary(part))) => {
                        let _ = back.send(part.to_vec()).await;
                    }
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                    _ => break,
                },
            }
        }
    });

    (says, hears)
}

async fn next(hears: &mut Receiver<Vec<u8>>) -> laravel::Result<Vec<u8>> {
    Ok(timeout(SOON, hears.recv()).await?.ok_or(Broken)?)
}

fn hello(session: &str) -> FromComputer {
    FromComputer::Hello(Hello {
        session: session.into(),
        version: "0.1.0".into(),
        system: "macOS 15.2".into(),
        name: "Studio\u{202e}".into(),
        runs_as: "mara".into(),
        paused: false,
    })
}

impl Laptop {
    /// Connect with a code, as `nanocrew-link connect` does.
    async fn pair(code: &str) -> laravel::Result<Self> {
        Self::pair_on(open(), code).await
    }

    async fn pair_on((says, mut hears): (Sender<Vec<u8>>, Receiver<Vec<u8>>), code: &str) -> laravel::Result<Self> {
        let (keys, code) = (Keys::new()?, Code::read(code).ok_or(Broken)?);
        let (clear, mut meeting) = Meeting::pair(&keys, &code)?;
        says.send([clear, meeting.say()?].concat()).await?;
        meeting.hear(&next(&mut hears).await?)?;
        says.send(meeting.say()?).await?;
        let server = meeting.their_key().ok_or(Broken)?;
        let mut line = Line {
            says,
            hears,
            sealed: meeting.done()?,
        };
        line.say(hello("pairing")).await?;
        assert!(matches!(line.hear().await?, ToComputer::Welcome { .. }));

        Ok(Self { keys, server })
    }

    /// Start to work, as one start of the program.
    async fn line(&self, session: &str) -> laravel::Result<Line> {
        self.line_on(open(), session).await
    }

    async fn line_on(
        &self,
        (says, mut hears): (Sender<Vec<u8>>, Receiver<Vec<u8>>),
        session: &str,
    ) -> laravel::Result<Line> {
        let (clear, mut meeting) = Meeting::connect(&self.keys, &self.server)?;
        says.send([clear, meeting.say()?].concat()).await?;
        meeting.hear(&next(&mut hears).await?)?;
        let mut line = Line {
            says,
            hears,
            sealed: meeting.done()?,
        };
        line.say(hello(session)).await?;

        Ok(line)
    }

    async fn works(&self, session: &str) -> laravel::Result<Line> {
        let mut line = self.line(session).await?;
        assert!(matches!(line.hear().await?, ToComputer::Welcome { .. }));

        Ok(line)
    }
}

impl Line {
    async fn say(&mut self, message: FromComputer) -> laravel::Result<()> {
        for part in self.sealed.seal(&message)? {
            self.says.send(part).await?;
        }

        Ok(())
    }

    async fn hear(&mut self) -> laravel::Result<ToComputer> {
        loop {
            let part = next(&mut self.hears).await?;

            match self.sealed.open(&part)? {
                None | Some(ToComputer::Ping) => {}
                Some(message) => return Ok(message),
            }
        }
    }

    async fn start(&mut self) -> laravel::Result<Start> {
        match self.hear().await? {
            ToComputer::Start(start) => Ok(start),
            _ => panic!("nothing was to start"),
        }
    }

    async fn report(&mut self, number: &str, state: State, output: &str) -> laravel::Result<()> {
        self.say(FromComputer::Report(Report {
            number: number.into(),
            state,
            output: output.into(),
        }))
        .await
    }
}

/// Someone with a connected computer called Studio, and a nano they picked for it.
async fn set_up(mode: ApprovalMode, asks: bool) -> laravel::Result<(User, Nano, Laptop)> {
    let mut user = User::factory().create().await?;
    update!(user { approval_mode: mode }).await?;
    let nano = Nano::factory().of(&user).create().await?;
    app::actions::nanos::open_conversation(&nano).await?;
    let offered = own_computers::offer(&user, &login()).await?;
    let laptop = Laptop::pair(&offered.code).await?;
    let mut computer = computer(&user).await?;
    update!(computer { asks: asks }).await?;
    computer.nanos().sync(&[nano.id]).await?;

    Ok((user, nano, laptop))
}

async fn computer(user: &User) -> laravel::Result<OwnComputer> {
    OwnComputer::query()
        .filter(OwnComputer::user_id.eq(user.id))
        .first_or_fail()
        .await
}

async fn command() -> laravel::Result<OwnCommand> {
    OwnCommand::query()
        .order_by(OwnCommand::id.desc())
        .first_or_fail()
        .await
}

async fn becomes(state: OwnCommandState) -> laravel::Result<()> {
    timeout(SOON, async {
        while command().await?.state != state {
            sleep(Duration::from_millis(10)).await;
        }

        Ok(())
    })
    .await?
}

async fn chat(nano: &Nano, user: &User) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, user).await?)?)
}

fn runs(command: &str) -> Reply {
    Reply::call(
        "run_on_computer",
        json!({ "computer": "Studio", "command": command, "folder": "/srv" }),
    )
}

async fn say_yes(app: &Application, user: &User, nano: &Nano) -> laravel::Result<()> {
    let card = &chat(nano, user).await?["cards"][0];
    app.post(format!("/nanos/{}/approvals", nano.id))
        .acting_as(user)
        .json(json!({
            "message_id": card["message_id"],
            "calls": [card["questions"][0]["id"]],
            "approve": true,
            "always": false,
        }))
        .await
        .assert_redirect();

    Ok(())
}

#[laravel::test]
async fn a_code_connects_one_computer_that_nobody_may_use_yet(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let offered = app
        .post("/settings/my-computers/codes")
        .acting_as(&user)
        .json(json!({}))
        .await;
    let code = offered.json()["code"].as_str().expect("a code").to_owned();
    // The database doesn't have all of it...
    let saved = OwnComputerCode::query().first_or_fail().await?;
    assert!(!code.contains(&saved.encrypted_secret) && code != saved.code);

    let laptop = Laptop::pair(&code).await?;
    assert!(Laptop::pair(&code).await.is_err());

    let computer = computer(&user).await?;
    assert_eq!(
        (computer.name.as_str(), computer.runs_as.as_str(), computer.asks),
        ("Studio", "mara", true)
    );
    assert!(own_computers::usable(&nano, (&user).into()).await?.is_empty());

    let _line = laptop.works("one").await?;
    let page = app.get("/settings/my-computers").acting_as(&user).await;
    assert!(page.text().contains("Studio") && !page.text().contains(&computer.public_key));

    // Whoever has another key hears nothing...
    let stranger = Laptop {
        keys: Keys::new()?,
        server: Keys::new()?.public,
    };
    assert!(stranger.line("two").await.is_err());

    Ok(())
}

#[laravel::test]
async fn a_computer_connects_and_works_at_the_real_address(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let offered = app
        .post("/settings/my-computers/codes")
        .acting_as(&user)
        .json(json!({}))
        .await;
    let code = offered.json()["code"].as_str().expect("a code").to_owned();

    let laptop = Laptop::pair_on(open_at_address(&app).await, &code).await?;
    let mut line = laptop.line_on(open_at_address(&app).await, "one").await?;
    assert!(matches!(line.hear().await?, ToComputer::Welcome { .. }));
    assert!(own_computers::is_connected(&computer(&user).await?).await);
    assert!(is_logged(Did::OwnComputerConnected).await?);

    Ok(())
}

fn behind_a_proxy() -> Application {
    app::testing::configure().with_env("TRUSTED_PROXIES", "*").create()
}

#[laravel::test(app = behind_a_proxy)]
async fn strangers_keep_no_computer_from_connecting(app: Application) -> laravel::Result<()> {
    let hers = "X-Forwarded-For: 203.0.113.7\r\n";
    let stranger = "X-Forwarded-For: 198.51.100.4\r\n";
    let user = User::factory().create().await?;
    let laptop = Laptop::pair(&own_computers::offer(&user, &login()).await?.code).await?;

    // More than strangers get, one after the other. Whoever showed who they are doesn't count...
    let mut lines = Vec::new();
    for session in 0..25 {
        let mut line = laptop
            .line_on(open_from(&app, hers).await, &session.to_string())
            .await?;
        assert!(matches!(line.hear().await?, ToComputer::Welcome { .. }));
        lines.push(line);
    }

    let browser = Browser::new(&app);
    let mut open = Vec::new();
    let refused = loop {
        let (answer, line) = browser.knock(PATH, &format!("{UPGRADE}{stranger}")).await;
        open.push(line);

        if !answer.starts_with("HTTP/1.1 101") {
            break answer;
        }
    };
    assert!(refused.starts_with("HTTP/1.1 503"), "{refused}");
    assert!(open.len() < 30, "{}", open.len());

    let mut line = laptop.line_on(open_from(&app, hers).await, "last").await?;
    assert!(matches!(line.hear().await?, ToComputer::Welcome { .. }));

    Ok(())
}

#[laravel::test]
async fn whoever_says_nothing_makes_room_for_others(_app: Application) -> laravel::Result<()> {
    static DOOR: Strangers = Strangers::new();
    let (_says, mut hears) = open_with(|wire| wire.stranger = DOOR.let_in(None));
    let others: Vec<_> = (0..499).map(|_| DOOR.let_in(None)).collect();

    assert!(timeout(Duration::from_millis(100), hears.recv()).await.is_err());
    let _last = DOOR.let_in(None);
    // Long before its ten seconds are over...
    assert_eq!(
        timeout(Duration::from_secs(3), hears.recv()).await.expect("an end"),
        None
    );
    drop(others);

    Ok(())
}

#[laravel::test]
async fn a_code_needs_a_login_that_still_counts(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    assert!(own_computers::offer(&user, &ended_login()).await.is_err());
    assert_eq!(OwnComputerCode::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn its_owner_says_yes_and_the_nano_hears_how_it_went(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano, laptop) = set_up(ApprovalMode::Never, true).await?;
    let mut line = laptop.works("one").await?;
    let fake = ai::fake()
        .script::<NanoAgent>([runs("ls\u{202e}")])
        .script::<NanoAgent>([Reply::text("There are two.")])
        .prevent_stray_prompts();

    let run = runs::enqueue(&nano, &user, Trigger::Message, "What's in /srv?").await?;
    settle(&nano).await?;
    let question = chat(&nano, &user).await?["cards"][0]["questions"][0].clone();
    assert_eq!(question["computer"]["name"], "Studio");
    assert_eq!(question["computer"]["runs_as"], "mara");
    assert_eq!(question["outdated"], false);
    assert_eq!(OwnCommand::query().count().await?, 0);

    say_yes(&app, &user, &nano).await?;
    let start = line.start().await?;
    assert_eq!(
        (start.command.as_str(), start.folder.as_deref(), start.nano.as_str()),
        ("ls\u{202e}", Some("/srv"), nano.name.as_str())
    );
    line.report(&start.number, State::Ended(0), "private-a\nprivate-b\n")
        .await?;
    settle(&nano).await?;

    assert_eq!(command().await?.state, OwnCommandState::Ended);
    assert_eq!(Run::find_or_fail(run.id).await?.status, RunStatus::Completed);
    // A file there can hold anyone's words...
    assert!(approvals::has_outside_content(&nano).await?);
    fake.assert_prompted::<NanoAgent>(|prompt| prompt.text.contains("What's in /srv?"));

    // Others in the space see that something was done there, and nothing of what...
    let other = User::factory().create().await?;
    join(&other, space_of(&user)).await?;
    assert!(chat(&nano, &user).await?.to_string().contains("private-a"));
    let theirs = chat(&nano, &other).await?.to_string();
    assert!(!theirs.contains("private-a") && !theirs.contains("/srv\""), "{theirs}");

    Ok(())
}

#[laravel::test]
async fn a_yes_is_only_for_the_computer_on_the_card(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano, laptop) = set_up(ApprovalMode::Ask, true).await?;
    let _line = laptop.works("one").await?;
    let _fake = ai::fake()
        .script::<NanoAgent>([runs("ls")])
        .script::<NanoAgent>([Reply::text("It's gone.")])
        .prevent_stray_prompts();
    runs::enqueue(&nano, &user, Trigger::Message, "Look").await?;
    settle(&nano).await?;

    // Another one gets its name...
    own_computers::disconnect(computer(&user).await?).await?;
    let another = Laptop::pair(&own_computers::offer(&user, &login()).await?.code).await?;
    computer(&user).await?.nanos().sync(&[nano.id]).await?;
    let _another = another.works("two").await?;
    let shown = chat(&nano, &user).await?;
    assert_eq!(shown["cards"][0]["questions"][0]["outdated"], true, "{shown}");

    say_yes(&app, &user, &nano).await?;
    settle(&nano).await?;
    assert_eq!(OwnCommand::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn without_a_yes_a_model_checks_and_stop_reaches_the_computer(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano, laptop) = set_up(ApprovalMode::Never, false).await?;
    let mut line = laptop.works("one").await?;
    let fake = ai::fake()
        .script::<NanoAgent>([runs("make")])
        .script::<Reviewer>([Reply::text(PASS)])
        .script::<NanoAgent>([Reply::text("Never said.")])
        .prevent_stray_prompts();

    runs::enqueue(&nano, &user, Trigger::Message, "Build it").await?;
    let start = line.start().await?;
    fake.assert_prompted::<Reviewer>(|prompt| {
        prompt.text.contains("Studio") && prompt.text.contains("mara") && prompt.text.contains("make")
    });
    line.report(&start.number, State::Running, "").await?;
    becomes(OwnCommandState::Running).await?;
    let shown = chat(&nano, &user).await?;
    assert_eq!(shown["commands"][0]["computer"], "Studio", "{shown}");

    app.post(format!("/nanos/{}/stop", nano.id)).acting_as(&user).await;
    assert!(matches!(line.hear().await?, ToComputer::Stop { number } if number == start.number));
    line.report(&start.number, State::Stopped, "half").await?;
    becomes(OwnCommandState::Stopped).await?;
    settle(&nano).await
}

#[laravel::test]
async fn after_a_break_it_is_only_asked_what_became_of_a_command(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano, laptop) = set_up(ApprovalMode::Never, false).await?;
    let mut line = laptop.works("one").await?;
    let _fake = ai::fake()
        .script::<NanoAgent>([runs("make")])
        .script::<Reviewer>([Reply::text(PASS)])
        .script::<NanoAgent>([Reply::text("Nobody knows.")])
        .prevent_stray_prompts();

    runs::enqueue(&nano, &user, Trigger::Message, "Build it").await?;
    let start = line.start().await?;
    drop(line);

    let mut line = laptop.works("two").await?;
    assert!(matches!(line.hear().await?, ToComputer::Look { number } if number == start.number));
    line.report(&start.number, State::Lost, "").await?;
    settle(&nano).await?;
    assert_eq!(command().await?.state, OwnCommandState::Lost);
    assert!(
        chat(&nano, &user)
            .await?
            .to_string()
            .contains("nobody knows how it ended")
    );

    // What's over stays as it was...
    line.report(&start.number, State::Ended(0), "late").await?;
    line.say(FromComputer::Pong).await?;
    sleep(Duration::from_millis(100)).await;
    assert_eq!(command().await?.state, OwnCommandState::Lost);

    Ok(())
}

#[laravel::test]
async fn nobody_is_asked_about_a_computer_that_is_off(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano, _laptop) = set_up(ApprovalMode::Ask, true).await?;
    let _fake = ai::fake()
        .script::<NanoAgent>([runs("ls")])
        .script::<NanoAgent>([Reply::text("It's off.")])
        .prevent_stray_prompts();

    runs::enqueue(&nano, &user, Trigger::Message, "Look").await?;
    settle(&nano).await?;

    let shown = chat(&nano, &user).await?;
    assert_eq!(shown["cards"], json!([]));
    assert!(shown.to_string().contains("isn't connected now"), "{shown}");

    Ok(())
}

#[laravel::test]
async fn what_came_from_outside_always_asks(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano, _laptop) = set_up(ApprovalMode::Never, false).await?;
    let run = async |chain: &str, bytes: Option<u64>| {
        create!(Run {
            nano_id: nano.id,
            user_id: user.id,
            trigger: Trigger::Routine,
            status: RunStatus::Completed,
            prompt: "Go",
            prompt_saved: true,
            attempts: 1_u32,
            chain: chain,
            webhook_bytes: bytes,
        })
        .await
    };

    let own = run("own", None).await?;
    assert!(!own_commands::whether_asked(&nano, &own).await?["Studio"]);
    let sent = run("sent", Some(3)).await?;
    assert!(own_commands::whether_asked(&nano, &sent).await?["Studio"]);
    // Also what that set off...
    let later = run("sent", None).await?;
    assert!(own_commands::whether_asked(&nano, &later).await?["Studio"]);

    // They pressed Send, but an artifact wrote it...
    let mut written = run("written", None).await?;
    update!(written {
        trigger: Trigger::Artifact
    })
    .await?;
    assert!(own_commands::whether_asked(&nano, &written).await?["Studio"]);
    let later = run("written", None).await?;
    assert!(own_commands::whether_asked(&nano, &later).await?["Studio"]);

    Ok(())
}

#[laravel::test]
async fn a_second_program_with_its_key_is_told_to_its_owner(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, _nano, laptop) = set_up(ApprovalMode::Ask, true).await?;
    let mut first = laptop.works("one").await?;
    let _second = laptop.works("two").await?;

    assert!(matches!(
        first.hear().await?,
        ToComputer::Goodbye { why: Why::Replaced }
    ));
    assert!(computer(&user).await?.replaced_at.is_some());

    Ok(())
}

#[laravel::test]
async fn a_computer_that_goes_quiet_is_gone_although_it_is_pinged(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, _nano, laptop) = set_up(ApprovalMode::Ask, true).await?;
    let id = computer(&user).await?.id;
    let wire = open_with(|wire| {
        wire.ping_every = Duration::from_millis(50);
        wire.gone_after = Duration::from_millis(500);
    });
    let mut line = laptop.line_on(wire, "one").await?;
    assert!(matches!(line.hear().await?, ToComputer::Welcome { .. }));
    let lines = laravel::resolve::<Lines>().await?;
    assert!(lines.is_open(id));

    // It reads every ping and never answers...
    assert!(line.hear().await.is_err());
    assert!(!lines.is_open(id));

    Ok(())
}

#[laravel::test]
async fn nothing_starts_there_once_the_work_was_stopped(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano, laptop) = set_up(ApprovalMode::Never, false).await?;
    let _line = laptop.works("one").await?;
    let computer = computer(&user).await?;
    let mut run = create!(Run {
        nano_id: nano.id,
        user_id: user.id,
        trigger: Trigger::Message,
        status: RunStatus::Running,
        prompt: "Go",
        prompt_saved: true,
        attempts: 1_u32,
        chain: "stopped",
    })
    .await?;
    update!(run { stopping: true }).await?;

    let started = own_commands::start(&nano, Some(run.id), &computer, "make", None).await;
    assert!(started.is_err_and(|error| error.to_string().contains("was stopped")));
    assert_eq!(OwnCommand::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_disconnected_computer_is_let_go(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, _nano, laptop) = set_up(ApprovalMode::Ask, true).await?;
    let mut line = laptop.works("one").await?;
    let id = computer(&user).await?.id;

    // Nobody else can...
    let other = User::factory().create().await?;
    app.delete(format!("/settings/my-computers/{id}"))
        .acting_as(&other)
        .await
        .assert_not_found();
    app.delete(format!("/settings/my-computers/{id}"))
        .acting_as(&user)
        .await
        .assert_redirect();

    let goodbye = |message: &ToComputer| matches!(message, ToComputer::Goodbye { why: Why::Disconnected });
    assert!(goodbye(&line.hear().await?));
    // It hears the same if it was off...
    assert!(goodbye(&laptop.line("two").await?.hear().await?));
    assert!(!laravel::resolve::<Lines>().await?.is_open(id));

    Ok(())
}

#[laravel::test]
async fn leaving_a_space_takes_its_nanos_off(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, own, _laptop) = set_up(ApprovalMode::Ask, true).await?;
    let host = User::factory().create().await?;
    let theirs = Nano::factory().of(&host).create().await?;
    join(&user, space_of(&host)).await?;
    computer(&user).await?.nanos().sync(&[own.id, theirs.id]).await?;
    assert_eq!(own_computers::usable(&theirs, (&user).into()).await?.len(), 1);
    // It never is for anyone else...
    assert!(own_computers::usable(&theirs, (&host).into()).await?.is_empty());

    let membership = SpaceMember::query()
        .filter(SpaceMember::space_id.eq(space_of(&host)))
        .filter(SpaceMember::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    assert!(members::remove(&membership, &host).await?);
    assert!(!spaces::choices(&user).await?.is_empty());

    assert!(own_computers::usable(&theirs, (&user).into()).await?.is_empty());
    assert_eq!(own_computers::usable(&own, (&user).into()).await?.len(), 1);

    Ok(())
}
