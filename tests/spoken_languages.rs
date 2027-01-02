//! Writing down speech on the server itself. Only the last test needs the real models, and is left out without them.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use app::actions::{spending, spoken_languages, voice};
use app::models::{Listens, ModelConnection, Provider, SpeechPack, UsageRecord, User};
use app::services::voice::here;
use app::services::voice::here::decode::{Unusable, decode};
use app::services::voice::here::downloads::{self, Downloads, Progress};
use app::services::voice::here::languages::{Language, PACKS, Pack};
use app::services::voice::listen::Sound;
use flate2::Compression;
use flate2::write::GzEncoder;
use laravel::http::client::{self, Attachment};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use sha2::{Digest, Sha256};

const WEBM: &[u8] = include_bytes!("fixtures/recordings/chrome.webm");
const MP4: &[u8] = include_bytes!("fixtures/recordings/safari.mp4");
const OGG: &[u8] = include_bytes!("fixtures/recordings/telegram.ogg");

/// Someone reading a sentence from Howards End. NOTICE says where it's from.
const SPEECH: &[u8] = include_bytes!("fixtures/recordings/speech.ogg");

/// An install with a folder of its own, where the models would be and the storage is.
struct Install<'a> {
    folder: PathBuf,
    app: &'a Application,
}

impl Drop for Install<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// One whose server can listen.
fn listening() -> Application {
    let folder = std::env::temp_dir().join(format!("nanocrew-speech-{}", laravel::str::uuid7()));
    fs::create_dir_all(folder.join("models")).expect("a folder");
    fs::write(folder.join("models/en-ru-uk.tzf"), "").expect("a file");
    // Pages start from a file in there...
    symlink(
        concat!(env!("CARGO_MANIFEST_DIR"), "/resources"),
        folder.join("resources"),
    )
    .expect("a link");
    here::listen_with(listener());

    app::testing::configure()
        .with_envs([
            ("SHARE_SERVER_MODEL", "false"),
            ("ANTHROPIC_API_KEY", ""),
            ("GEMINI_API_KEY", ""),
            ("OPENAI_API_KEY", ""),
            ("XAI_API_KEY", ""),
        ])
        .with_env("SPEECH_MODELS", folder.join("models").display().to_string())
        .with_config(move |config, _| config.app.base_path = folder)
        .create()
}

impl<'a> Install<'a> {
    fn of(app: &'a Application) -> Self {
        Self {
            folder: app.config().app.base_path.clone(),
            app,
        }
    }

    /// What the process that listens says next.
    fn hears(&self, answer: &str) {
        fs::write(self.folder.join("models/answer"), answer).expect("a file");
    }

    /// What it was started with last.
    fn asked(&self) -> String {
        fs::read_to_string(self.folder.join("models/asked")).unwrap_or_default()
    }

    async fn say(&self, user: &User, sound: &[u8]) -> TestResponse {
        self.app
            .post("/dictation")
            .acting_as(user)
            .form([("seconds", "1")])
            .attach("sound", Attachment::from_data(sound.to_vec(), "sound.bin"))
            .await
    }
}

/// Stands in for the process that listens. It says what the test wrote down for it.
fn listener() -> &'static Path {
    static LISTENER: OnceLock<PathBuf> = OnceLock::new();

    LISTENER.get_or_init(|| {
        let file = std::env::temp_dir().join(format!("nanocrew-listener-{}", laravel::str::uuid7()));
        let script = "#!/bin/sh\n/bin/cat > /dev/null\necho \"$@ [$(/usr/bin/env | /usr/bin/cut -d= -f1 | /usr/bin/tr '\\n' ' ')]\" \
                      > \"$2/asked\"\n/bin/cat \"$2/answer\"\n";
        fs::write(&file, script).expect("a file");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("a program");

        file
    })
}

async fn connect(user: &User, provider: Provider) -> laravel::Result<ModelConnection> {
    let user_id = user.id;

    ModelConnection::factory()
        .state(move |made, _| made.user_id(user_id).provider(provider))
        .create()
        .await
}

fn pack(name: &str) -> &'static Pack {
    Pack::named(name).expect("a pack we know")
}

async fn progress(pack: &Pack) -> laravel::Result<Option<Progress>> {
    Ok(laravel::resolve::<Downloads>().await?.of(pack))
}

/// Wait until a download is over, and say how it ended.
async fn ended(pack: &Pack) -> laravel::Result<Option<Progress>> {
    for _ in 0..500 {
        match progress(pack).await? {
            Some(Progress::Downloading { .. }) => tokio::time::sleep(Duration::from_millis(10)).await,
            ended => return Ok(ended),
        }
    }

    panic!("the download never ended");
}

/// What's in the folder with the added languages.
fn files() -> Vec<String> {
    fs::read_dir(downloads::folder())
        .into_iter()
        .flatten()
        .flatten()
        .map(|file| file.file_name().to_string_lossy().into_owned())
        .collect()
}

/// A pack with these bytes, as if Nanocrew knew it, and what's downloaded for it.
fn made(name: &'static str, bytes: &[u8]) -> (&'static Pack, Vec<u8>) {
    let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
    packed.write_all(bytes).expect("it's only memory");
    let packed = packed.finish().expect("it's only memory");
    let sha256: String = Sha256::digest(&packed)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let pack = Pack {
        name,
        packed_bytes: packed.len() as u64,
        bytes: bytes.len() as u64,
        sha256: sha256.leak(),
        languages: &[Language {
            code: "xx",
            in_pack: "xx",
            name: "Test",
        }],
    };

    (Box::leak(Box::new(pack)), packed)
}

#[laravel::test(app = listening)]
async fn listens_for_whoever_has_nothing_else(app: Application) -> laravel::Result<()> {
    let install = Install::of(&app);
    let http = client::fake().prevent_stray_requests();
    let user = User::factory().create().await?;
    connect(&user, Provider::Anthropic).await?;
    install.hears(r#"{"text":" Good morning. "}"#);

    let card = voice::card(&user).await?;
    let listener = card.listener.expect("the server listens");
    assert_eq!((listener.name.as_str(), listener.provider), ("TinyASR", None));
    assert!(
        card.told && card.has_server,
        "nobody is asked, because the sound stays here"
    );

    let response = install.say(&user, OGG).await;
    response.assert_ok();
    assert_eq!(response.json()["text"], "Good morning.");
    // It got none of our settings, and nobody else got anything...
    assert!(install.asked().starts_with("write-down-speech "), "{}", install.asked());
    assert!(!install.asked().contains("APP_"), "{}", install.asked());
    http.assert_nothing_sent();
    assert_eq!(UsageRecord::query().count().await?, 0, "it's free");

    Ok(())
}

#[laravel::test(app = listening)]
async fn whoever_has_a_model_keeps_it_and_can_switch(app: Application) -> laravel::Result<()> {
    let install = Install::of(&app);
    let user = User::factory().create().await?;
    connect(&user, Provider::OpenRouter).await?;
    install.hears(r#"{"text":"Here."}"#);

    let card = voice::card(&user).await?;
    assert_eq!(card.listener.expect("a model").name, "GPT Transcribe");

    install
        .app
        .patch("/settings/voice")
        .acting_as(&user)
        .json(serde_json::json!({ "listens": "server" }))
        .await
        .assert_redirect();

    let card = voice::card(&user).await?;
    assert_eq!(card.listens, Listens::Server);
    assert_eq!(card.listener.expect("the server").name, "TinyASR");

    let _http = client::fake().prevent_stray_requests();
    assert_eq!(install.say(&user, WEBM).await.json()["text"], "Here.");

    Ok(())
}

#[laravel::test(app = listening)]
async fn nothing_steps_in_for_a_pick_that_is_gone(app: Application) -> laravel::Result<()> {
    let install = Install::of(&app);
    let user = User::factory().create().await?;
    let connection = connect(&user, Provider::OpenRouter).await?;
    let login = app::testing::login();
    voice::pick(&user, &login, Some((connection.id, "openai/whisper-1".to_owned()))).await?;
    connection.delete().await?;
    install.hears(r#"{"text":"Never."}"#);

    install.say(&user, WEBM).await.assert_status(409);
    assert_eq!(install.asked(), "", "the server didn't listen instead");

    // The same the other way around...
    let other = User::factory().create().await?;
    connect(&other, Provider::OpenRouter).await?;
    voice::listen_with(&other, &login, Listens::Server).await?;
    fs::remove_file(install.folder.join("models/en-ru-uk.tzf"))?;
    let http = client::fake().prevent_stray_requests();

    let card = voice::card(&other).await?;
    assert!(card.listener.is_none() && !card.has_server);
    assert_eq!(card.gone.as_deref(), Some("TinyASR"));
    install.say(&other, WEBM).await.assert_status(409);
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test(app = listening)]
async fn writes_down_voice_messages_without_asking(app: Application) -> laravel::Result<()> {
    let install = Install::of(&app);
    let http = client::fake().prevent_stray_requests();
    let user = User::factory().create().await?;
    install.hears(r#"{"text":"Buy milk."}"#);

    let sound = Sound::read(OGG.to_vec(), Some(1)).expect("a recording");
    let heard = voice::hear_from_afar(&user, sound).await?;
    assert!(matches!(heard, Ok(text) if text == "Buy milk."));
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test(app = listening)]
async fn says_which_language_is_missing_and_who_can_add_it(app: Application) -> laravel::Result<()> {
    let install = Install::of(&app);
    let installer = User::factory().create().await?;
    let other = User::factory().create().await?;
    install.hears(r#"{"not_added":"de"}"#);

    let answer = install.say(&installer, OGG).await;
    answer.assert_status(409);
    let answer = answer.json();
    assert!(answer["message"].as_str().is_some_and(|text| text.contains("German")));
    assert_eq!(answer["language"]["pack"], "fr-de");
    assert_eq!(answer["language"]["megabytes"], 33);

    let answer = install.say(&other, OGG).await.json();
    assert!(
        answer["message"]
            .as_str()
            .is_some_and(|text| text.contains("Ask whoever runs")),
        "{answer}"
    );
    assert_eq!(answer["language"], Value::Null);

    // It can tell this one apart, but nothing writes it down...
    install.hears(r#"{"not_added":"ca"}"#);
    let answer = install.say(&installer, OGG).await.json();
    assert!(
        answer["message"]
            .as_str()
            .is_some_and(|text| text.contains("Catalan, which this server can’t"))
    );
    assert_eq!(answer["language"], Value::Null);

    Ok(())
}

#[laravel::test(app = listening)]
async fn says_what_is_wrong_with_a_recording(app: Application) -> laravel::Result<()> {
    let install = Install::of(&app);
    let user = User::factory().create().await?;

    for (answer, says) in [
        (r#""unreadable""#, "broken"),
        (r#""too_long""#, "too long"),
        ("what?", "couldn’t write that down"),
    ] {
        install.hears(answer);
        let response = install.say(&user, OGG).await;
        response.assert_status(502);
        assert!(
            response.json()["message"]
                .as_str()
                .is_some_and(|text| text.contains(says)),
            "{says}"
        );
    }

    Ok(())
}

#[laravel::test(app = listening)]
async fn a_pause_holds_it_back_and_a_limit_does_not(app: Application) -> laravel::Result<()> {
    let install = Install::of(&app);
    let user = User::factory().create().await?;
    let login = app::testing::login();
    install.hears(r#"{"text":"Hello."}"#);

    spending::limit(&user, &login, Some(0.0)).await?;
    install.say(&user, OGG).await.assert_ok();

    spending::pause(&user).await?;
    install.say(&user, OGG).await.assert_status(409);

    Ok(())
}

#[laravel::test(app = listening)]
async fn only_whoever_runs_the_install_adds_and_removes(app: Application) -> laravel::Result<()> {
    let install = Install::of(&app);
    let _http = client::fake().with("*", 500);
    let installer = User::factory().create().await?;
    let other = User::factory().create().await?;
    let german = serde_json::json!({ "pack": "fr-de" });
    let add = |user| {
        install
            .app
            .post("/settings/voice/languages")
            .acting_as(user)
            .json(&german)
    };

    add(&other).await.assert_not_found();
    assert_eq!(SpeechPack::query().count().await?, 0);
    add(&installer).await.assert_redirect();
    add(&installer).await.assert_redirect();
    assert_eq!(SpeechPack::query().count().await?, 1, "twice is once");

    let seen = spoken_languages::card(&other).await?.expect("the server listens");
    assert!(!seen.manages);
    let names: Vec<_> = seen.packs.iter().map(|pack| pack.name).collect();
    assert_eq!(names, ["en-ru-uk", "fr-de"], "only what there is");
    let all = spoken_languages::card(&installer).await?.expect("the server listens");
    assert_eq!(all.packs.len(), PACKS.len());

    let remove = |user, name| {
        install
            .app
            .delete(format!("/settings/voice/languages/{name}"))
            .acting_as(user)
    };
    remove(&other, "fr-de").await.assert_not_found();
    remove(&installer, "en-ru-uk").await.assert_not_found();
    remove(&installer, "fr-de").await.assert_redirect();
    assert_eq!(SpeechPack::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = listening)]
async fn what_arrives_is_checked_and_nothing_half_done_stays(app: Application) -> laravel::Result<()> {
    let _install = Install::of(&app);
    let (pack, packed) = made("made-one", &b"a model ".repeat(5000));
    let downloads = laravel::resolve::<Downloads>().await?;
    let mut wrong = packed.clone();
    wrong[100] ^= 1;

    for answer in [packed[..50].to_vec(), wrong, [packed.as_slice(), b"more"].concat()] {
        let _http = client::fake().with("*", client::response().body(answer));
        downloads.start(pack, || ());
        assert!(matches!(ended(pack).await?, Some(Progress::Failed { .. })));
        assert_eq!(files(), [""; 0]);
        assert!(!downloads.is_due(pack), "it waits before it tries again by itself");
    }

    let http = client::fake().with("*", 429);
    downloads.start(pack, || ());
    let Some(Progress::Failed { why }) = ended(pack).await? else {
        panic!("it can't have worked")
    };
    assert!(why.contains("in a few minutes"), "{why}");
    drop(http);

    // Someone who tries again right away doesn't have to wait...
    let http = client::fake().with("*", client::response().body(packed));
    downloads.start(pack, || ());
    assert_eq!(ended(pack).await?, None);
    http.assert_sent(|request| request.url() == pack.address().as_str() && pack.address().contains("688bb321"));
    assert_eq!(files(), [pack.file_name()]);
    assert_eq!(fs::read(downloads::file_of(pack))?, b"a model ".repeat(5000));

    downloads.remove(pack)?;
    assert_eq!(files(), [""; 0]);

    Ok(())
}

#[laravel::test(app = listening)]
async fn one_that_is_removed_on_its_way_does_not_come_back(app: Application) -> laravel::Result<()> {
    let _install = Install::of(&app);
    let (pack, packed) = made("made-two", b"a model");
    let downloads = laravel::resolve::<Downloads>().await?;
    let _http = client::fake().with("*", client::response().body(packed));

    // It hasn't begun yet, because nothing was waited for...
    downloads.start(pack, || ());
    downloads.remove(pack)?;
    assert_eq!(progress(pack).await?, None);

    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert_eq!(files(), [""; 0]);
    }

    // And added once more, it's there...
    downloads.start(pack, || ());
    assert_eq!(ended(pack).await?, None);
    assert_eq!(files(), [pack.file_name()]);

    Ok(())
}

#[laravel::test(app = listening)]
async fn gets_again_what_a_restore_left_out_and_clears_the_rest(app: Application) -> laravel::Result<()> {
    let _install = Install::of(&app);
    User::factory().create().await?;
    let http = client::fake().with("*", 503);
    laravel::model::create!(SpeechPack { name: "fr-de" }).await?;
    laravel::model::create!(SpeechPack {
        name: "from-a-newer-one"
    })
    .await?;
    fs::create_dir_all(downloads::folder())?;

    for file in ["fr-de-000000000000.tzf", "fr-de-bad824503ae2.7.part", "not-ours.txt"] {
        fs::write(downloads::folder().join(file), "")?;
    }

    spoken_languages::complete().await?;
    assert!(matches!(ended(pack("fr-de")).await?, Some(Progress::Failed { .. })));
    http.assert_sent(|request| request.url().to_string().ends_with("/fr-de.tzf.gz"));
    assert_eq!(files(), ["not-ours.txt"]);

    // Once it's there, it's handed to whatever listens...
    fs::write(downloads::file_of(pack("fr-de")), "")?;
    let ready = spoken_languages::ready().await?;
    assert_eq!(ready.iter().map(|(pack, _)| pack.name).collect::<Vec<_>>(), ["fr-de"]);

    Ok(())
}

#[test]
fn reads_what_browsers_and_messengers_record() {
    for recording in [WEBM, MP4, OGG] {
        let sound = decode(recording.to_vec(), 600).expect("a recording");

        assert!((15_000..19_000).contains(&sound.len()), "{}", sound.len());
        // A tone at 440 Hz crosses the middle 880 times...
        let crossings = sound.windows(2).filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0).count();
        assert!((420..480).contains(&crossings), "{crossings}");
        assert_eq!(
            decode(recording.to_vec(), 0).map(|_| ()),
            Ok(()),
            "a few seconds more are fine"
        );
    }

    assert_eq!(
        decode(b"OggS and then nothing".to_vec(), 600),
        Err(Unusable::Unreadable)
    );
    assert_eq!(decode(WEBM[..100].to_vec(), 600), Err(Unusable::Unreadable));
    assert_eq!(decode(wav(20), 10), Err(Unusable::TooLong));
    assert_eq!(decode(wav(20), 20).map(|sound| sound.len()), Ok(20 * 16_000));
}

/// So many seconds of silence.
fn wav(seconds: u32) -> Vec<u8> {
    let size = seconds * 16_000 * 2;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(16_000_u32.to_le_bytes());
    file.extend(32_000_u32.to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend(size.to_le_bytes());
    file.resize(file.len() + size as usize, 0);

    file
}

#[test]
fn every_language_is_in_one_pack() {
    let mut codes: Vec<_> = PACKS
        .iter()
        .flat_map(|pack| pack.languages)
        .map(|language| language.code)
        .collect();
    let count = codes.len();
    codes.sort_unstable();
    codes.dedup();

    assert_eq!(codes.len(), count);
    assert_eq!(Pack::with("en").map(|(pack, _)| pack.is_built_in()), Some(true));
    assert!(PACKS.iter().all(|pack| pack.sha256.len() == 64));
}

/// Nanocrew's own process, with what `SPEECH_MODELS` says. [docs/development.md] says how to get them.
fn really(recording: &[u8]) -> Value {
    let folder = std::env::var("SPEECH_MODELS").expect("where the models are");
    let mut process = Command::new(env!("CARGO_BIN_EXE_nanocrew"))
        .args(["write-down-speech", &folder, "1", "600"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("it starts");
    process
        .stdin
        .take()
        .expect("a way in")
        .write_all(recording)
        .expect("it reads");
    let answer = process.wait_with_output().expect("it ends");
    assert!(answer.status.success());

    serde_json::from_slice(&answer.stdout).expect("an answer")
}

#[test]
#[ignore = "needs the models"]
fn writes_down_what_someone_says() {
    let answer = really(SPEECH);
    let text = answer["text"].as_str().expect("words");

    assert!(
        text.contains("unlikely people") && text.contains("several days"),
        "{text}"
    );
}

#[test]
#[ignore = "needs the models"]
fn hears_nothing_where_nobody_speaks() {
    for recording in [WEBM, MP4, OGG, &wav(5)] {
        assert_eq!(really(recording), serde_json::json!({ "text": "" }));
    }

    assert_eq!(really(b"OggS and then nothing"), "unreadable");
}
