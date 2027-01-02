use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use app::actions::chat_apps::{accounts, setup};
use app::actions::nanos::open_conversation;
use app::ai::NanoAgent;
use app::models::{ChatAccount, ChatApp, ChatKind, ChatOutgoing, Did, Nano, Run, Trigger, User};
use app::services::chat_apps::Keys;
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::services::teams::Keys as TeamsKeys;
use app::testing::is_logged;
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::{KeyPair, RSA_PKCS1_SHA256, RsaKeyPair};
use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use laravel::ai::{Agent, Reply};
use laravel::crypt::encrypt_string;
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

const APP: &str = "c9e8c047-2a74-40a1-b28a-b162d5f5327c";
const TENANT: &str = "72f988bf-86f1-41af-91ab-2d7cd011db47";
const SECRET: &str = "made-up-client-secret";
const TOKEN: &str = "made-up-bot-token";
const SERVICE: &str = "https://smba.trafficmanager.net/emea/";
const CHAT: &str = "https://smba.trafficmanager.net/emea/v3/conversations/a:17I0";
const ADA: &str = "7faf8ab2-3d56-4244-b585-20c8a42ed2b8";

/// What Microsoft signs with. Making one takes a moment, so they share it.
static KEY: LazyLock<RsaKeyPair> = LazyLock::new(|| RsaKeyPair::generate(KeySize::Rsa2048).expect("a key"));

type Calls = Arc<Mutex<Vec<(String, Value)>>>;

/// Pretends to be Microsoft.
struct Microsoft {
    _http: client::HttpFake,
    calls: Calls,
    refusal: Arc<Mutex<Option<u16>>>,
    knows_us: Arc<Mutex<bool>>,
    sent: Mutex<u32>,
}

impl Microsoft {
    fn start() -> Self {
        let calls = Calls::default();
        let refusal = Arc::new(Mutex::new(None));
        let knows_us = Arc::new(Mutex::new(true));
        let (seen, planned, knows) = (calls.clone(), refusal.clone(), knows_us.clone());

        let http = client::fake()
            .with("login.microsoftonline.com/*", move |request: &Request| {
                assert!(request.url().contains(&format!("/{TENANT}/oauth2/v2.0/token")));

                if *knows.lock().expect("lock") {
                    client::response().json(json!({ "access_token": TOKEN, "expires_in": 3600 }))
                } else {
                    client::response()
                        .status(401)
                        .json(json!({ "error": "invalid_client" }))
                }
            })
            .with("login.botframework.com/*", |request: &Request| {
                client::response().json(if request.url().ends_with("/openidconfiguration") {
                    json!({ "jwks_uri": "https://login.botframework.com/v1/.well-known/keys" })
                } else {
                    json!({ "keys": [public("teams", "msteams"), public("web", "webchat")] })
                })
            })
            .with("smba.trafficmanager.net/*", move |request: &Request| {
                assert_eq!(
                    request.header("authorization"),
                    Some(format!("Bearer {TOKEN}").as_str())
                );

                if request.url().contains("/attachments/") {
                    return client::response().body(vec![b'x'; 12]);
                }

                seen.lock()
                    .expect("lock")
                    .push((request.url().to_string(), request.json().unwrap_or_default()));

                match planned.lock().expect("lock").take() {
                    Some(status) => client::response().status(status).json(json!({})),
                    None => client::response().json(json!({ "id": "1" })),
                }
            })
            .prevent_stray_requests();

        Self {
            _http: http,
            calls,
            refusal,
            knows_us,
            sent: Mutex::new(0),
        }
    }

    fn texts(&self) -> Vec<String> {
        let calls = self.calls.lock().expect("lock");

        calls
            .iter()
            .filter(|(_, body)| body["type"] == "message")
            .map(|(address, body)| {
                assert_eq!(address, &format!("{CHAT}/activities"));
                body["text"].as_str().unwrap_or_default().to_owned()
            })
            .collect()
    }

    fn last(&self) -> String {
        self.texts().pop().unwrap_or_default()
    }

    fn message(&self, text: &str) -> Value {
        let mut sent = self.sent.lock().expect("lock");
        *sent += 1;

        json!({
            "type": "message", "id": sent.to_string(), "timestamp": laravel::now().timestamp().to_string(),
            "serviceUrl": SERVICE, "channelId": "msteams",
            "from": { "id": "29:1XJKJ", "name": "Ada L", "aadObjectId": ADA },
            "conversation": { "conversationType": "personal", "id": "a:17I0" },
            "textFormat": "plain", "text": text,
            "attachments": [{ "contentType": "text/html", "content": format!("<div>{text}</div>") }],
            "channelData": { "tenant": { "id": TENANT } }
        })
    }
}

/// The key as Microsoft shows it, for one way to write to a bot.
fn public(id: &str, channel: &str) -> Value {
    // It's a header, the 256 bytes of the modulus, and the exponent...
    let modulus = &KEY.public_key().as_ref()[9..265];

    json!({ "kty": "RSA", "use": "sig", "kid": id, "endorsements": [channel], "e": "AQAB",
        "n": BASE64_URL_SAFE_NO_PAD.encode(modulus) })
}

fn claims() -> Value {
    let now = laravel::time::Timestamp::now().as_second();

    json!({ "iss": "https://api.botframework.com", "aud": APP, "serviceurl": SERVICE, "nbf": now - 10,
        "exp": now + 600 })
}

fn signed(key: &str, claims: &Value) -> String {
    let part = |value: &Value| BASE64_URL_SAFE_NO_PAD.encode(value.to_string());
    let about = json!({ "alg": "RS256", "typ": "JWT", "kid": key });
    let words = format!("{}.{}", part(&about), part(claims));
    let mut signature = vec![0; 256];
    KEY.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        words.as_bytes(),
        &mut signature,
    )
    .expect("a signature");

    format!("{words}.{}", BASE64_URL_SAFE_NO_PAD.encode(signature))
}

async fn post(app: &Application, call: &Value, token: &str) -> TestResponse {
    app.post("/api/teams")
        .header("authorization", format!("Bearer {token}"))
        .json(call)
        .await
}

/// Take in what Teams sent and let everything come of it, until nothing is left to send.
async fn take(app: &Application, nano: &Nano, call: &Value) -> laravel::Result<()> {
    post(app, call, &signed("teams", &claims())).await.assert_ok();

    for tick in ["handle-chat-apps", "fetch-chat-apps", "handle-chat-apps"] {
        app.tick(tick).await?;
    }

    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..6000 {
        if !runner.is_active(nano.id) {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    for _ in 0..40 {
        app.tick("send-chat-apps").await?;

        if ChatOutgoing::query().count().await? == 0 {
            return Ok(());
        }
    }

    panic!("something is stuck on its way to Teams");
}

/// Teams only calls public addresses.
fn public_app() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "https://crew.test")
        .create()
}

/// The install's owner, with a nano and Teams set up.
async fn install() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let mut nano = Nano::factory().of(&user).trusted().create().await?;
    update!(nano { name: "Ada".to_owned() }).await?;
    open_conversation(&nano).await?;
    let keys = Keys::Teams(TeamsKeys {
        app: APP.to_owned(),
        tenant: TENANT.to_owned(),
        secret: SECRET.to_owned(),
    });

    create!(ChatApp {
        kind: ChatKind::Teams,
        workspace: TENANT,
        workspace_name: "Microsoft Teams",
        app: APP,
        bot: APP,
        encrypted_tokens: encrypt_string(&keys.write()?)?,
    })
    .await?;

    Ok((user, nano))
}

async fn link(nano: &Nano) -> laravel::Result<ChatAccount> {
    create!(ChatAccount {
        kind: ChatKind::Teams,
        user_id: nano.creator_id,
        sender: ADA,
        chat: CHAT,
        name: "Ada L",
        nano_id: Some(nano.id),
        notices: true,
        read_up_to: "",
    })
    .await
}

fn form() -> Value {
    json!({ "app_id": APP.to_uppercase(), "tenant_id": TENANT, "client_secret": SECRET })
}

#[laravel::test(app = public_app)]
async fn whoever_installed_it_sets_up_teams(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::start();
    let user = User::factory().create().await?;
    let save = async |form: Value| {
        app.put("/settings/messaging/apps/teams")
            .acting_as(&user)
            .form(form)
            .await
    };

    // The secret's id instead of the secret, and one that Microsoft doesn't know...
    let mut wrong = form();
    wrong["client_secret"] = json!(TENANT);
    save(wrong).await.assert_invalid(&["client_secret"]);
    *microsoft.knows_us.lock().expect("lock") = false;
    save(form()).await.assert_invalid(&["client_secret"]);
    assert!(setup::current(ChatKind::Teams).await?.is_none());

    *microsoft.knows_us.lock().expect("lock") = true;
    save(form()).await.assert_redirect_to("/settings/messaging");
    let page = app.get("/settings/messaging").acting_as(&user).await;
    page.assert_ok().assert_dont_see(SECRET);
    page.assert_inertia()
        .equals("teamsApp.callback.address", "https://crew.test/api/teams")
        .equals("teamsApp.heard", false);

    let package = app.get("/settings/messaging/apps/teams/package").acting_as(&user).await;
    package.assert_ok();
    let other = User::factory().create().await?;
    app.get("/settings/messaging/apps/teams/package")
        .acting_as(&other)
        .await
        .assert_not_found();
    assert!(is_logged(Did::ServiceSetUp).await?);

    Ok(())
}

#[laravel::test]
async fn teams_only_calls_public_addresses(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.put("/settings/messaging/apps/teams")
        .acting_as(&user)
        .form(form())
        .await
        .assert_invalid(&["client_secret"]);

    Ok(())
}

#[laravel::test]
async fn only_what_microsoft_signed_for_this_bot_counts(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::start();
    let (_, nano) = install().await?;
    link(&nano).await?;
    let call = microsoft.message("Hi");
    let but = |name: &str, value: Value| {
        let mut claims = claims();
        claims[name] = value;
        signed("teams", &claims)
    };
    let right = signed("teams", &claims());
    let (words, _) = right.rsplit_once('.').expect("a signature");
    let now = laravel::time::Timestamp::now().as_second();

    for (why, token) in [
        ("no token", String::new()),
        ("no signature", format!("{words}.")),
        ("another bot", but("aud", json!(TENANT))),
        ("someone else", but("iss", json!("https://evil.test"))),
        ("too old", but("exp", json!(now - 3_600))),
        (
            "another address",
            but("serviceurl", json!("https://smba.trafficmanager.net/amer/")),
        ),
        ("a key for websites", signed("web", &claims())),
        ("an unknown key", signed("other", &claims())),
    ] {
        post(&app, &call, &token).await.assert_status(401);
        assert_eq!(ChatOutgoing::query().count().await?, 0, "{why}");
    }

    // Someone from another company is let through by Microsoft, but not by us...
    let mut foreign = call.clone();
    foreign["channelData"]["tenant"]["id"] = json!(APP);
    take(&app, &nano, &foreign).await?;
    assert_eq!(Run::query().count().await?, 0);
    assert!(microsoft.texts().is_empty());

    Ok(())
}

#[laravel::test]
async fn someone_links_and_writes_to_their_nano(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::start();
    let (user, nano) = install().await?;
    let _model = NanoAgent::fake().reply("**Done.** See `x`.");
    let code = accounts::offer(ChatKind::Teams, &user, &app::testing::login(), &nano)
        .await?
        .code;

    take(&app, &nano, &microsoft.message("Hi")).await?;
    assert!(microsoft.last().contains("only answers people who linked"));

    take(&app, &nano, &microsoft.message(&format!("link {code}"))).await?;
    assert!(microsoft.last().contains("Ada answers you here from now on."));
    let account = accounts::of(ChatKind::Teams, &user).await?.expect("an account");
    assert_eq!((&*account.sender, &*account.chat, &*account.name), (ADA, CHAT, "Ada L"));

    // The same one twice counts once...
    let call = microsoft.message("Do it");
    take(&app, &nano, &call).await?;
    take(&app, &nano, &call).await?;
    assert_eq!(microsoft.last(), "**Done.** See `x`.");
    let runs = Run::query().get().await?;
    assert_eq!(runs.len(), 1);
    assert_eq!((runs[0].trigger, runs[0].outside), (Trigger::Message, false));

    let app = setup::current(ChatKind::Teams).await?.expect("Teams is set up");
    assert!(app.heard_at.is_some());

    Ok(())
}

#[laravel::test]
async fn pictures_get_through_and_other_files_do_not(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::start();
    let (_, nano) = install().await?;
    link(&nano).await?;
    let _model = NanoAgent::fake().reply("Nice.");

    let mut file = microsoft.message("Read this");
    file["attachments"] = json!([{ "contentType": "application/vnd.microsoft.teams.file.download.info",
        "contentUrl": "https://crew.sharepoint.com/a.pdf", "name": "a.pdf" }]);
    take(&app, &nano, &file).await?;
    assert!(microsoft.last().contains("only take pictures"));
    assert_eq!(Run::query().count().await?, 0);

    let mut picture = microsoft.message("Look");
    picture["attachments"] = json!([{ "contentType": "image/png",
        "contentUrl": format!("{SERVICE}v3/attachments/1/views/original") }]);
    take(&app, &nano, &picture).await?;
    assert_eq!(microsoft.last(), "Nice.");

    Ok(())
}

#[laravel::test]
async fn trouble_is_said_to_whoever_set_it_up(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::start();
    let (_, nano) = install().await?;
    link(&nano).await?;
    let problem = || async {
        let app = setup::current(ChatKind::Teams).await.expect("to look").expect("Teams");
        app.problem
    };

    // Someone who removed the app isn't anyone else's trouble...
    *microsoft.refusal.lock().expect("lock") = Some(403);
    take(&app, &nano, &microsoft.message("switch")).await?;
    assert_eq!(problem().await, None);

    // A secret that ran out is...
    *microsoft.refusal.lock().expect("lock") = Some(401);
    *microsoft.knows_us.lock().expect("lock") = false;
    let call = microsoft.message("switch");
    post(&app, &call, &signed("teams", &claims())).await.assert_ok();
    app.tick("handle-chat-apps").await?;
    app.tick("send-chat-apps").await?;
    assert!(problem().await.is_some_and(|problem| problem.contains("secret")));

    // With a new one, the answer still arrives...
    *microsoft.knows_us.lock().expect("lock") = true;
    app.travel(2.minutes());
    app.tick("send-chat-apps").await?;
    assert_eq!(ChatOutgoing::query().count().await?, 0);
    assert_eq!(problem().await, None);

    Ok(())
}

#[laravel::test(app = public_app)]
async fn a_nano_answers_in_a_channel_when_it_is_mentioned(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::start();
    let _model = NanoAgent::fake()
        .reply("Hi all!")
        .reply("Only for you.")
        .prevent_stray_prompts();
    let (_, nano) = install().await?;
    link(&nano).await?;
    let thread = "19:abc@thread.tacv2;messageid=5";
    let in_channel = |text: &str, mentioned: &str| {
        let mut call = microsoft.message(text);
        call["conversation"] = json!({ "conversationType": "channel", "isGroup": true, "id": thread });
        call["recipient"] = json!({ "id": format!("28:{APP}"), "name": "Crew" });
        call["entities"] =
            json!([{ "type": "mention", "text": "<at>Crew</at>", "mentioned": { "id": mentioned, "name": "Crew" } }]);
        call
    };

    take(&app, &nano, &in_channel("<at>Crew</at> say hi", "28:another")).await?;
    assert!(microsoft.calls.lock().expect("lock").is_empty());

    take(&app, &nano, &in_channel("<at>Crew</at> say hi", &format!("28:{APP}"))).await?;
    let said = |microsoft: &Microsoft| {
        let calls = microsoft.calls.lock().expect("lock");
        let (address, body) = calls
            .iter()
            .rfind(|(_, body)| body["type"] == "message")
            .expect("an answer");

        (address.clone(), body["text"].clone())
    };
    let (address, text) = said(&microsoft);
    assert_eq!(text, json!("Hi all!"));
    assert!(address.contains("abc") && !address.starts_with(CHAT), "{address}");
    let account = ChatAccount::query().first_or_fail().await?;
    assert_eq!(account.chat, CHAT, "news still go to their own chat");

    take(&app, &nano, &microsoft.message("Psst")).await?;
    assert_eq!(said(&microsoft), (format!("{CHAT}/activities"), json!("Only for you.")));

    Ok(())
}

#[laravel::test]
async fn files_it_gives_come_as_a_link(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::start();
    let sandbox = app.swap(Sandbox::fake());
    let _model = NanoAgent::fake()
        .script([
            Reply::call("give_files", json!({ "files": ["tea.md"] })),
            Reply::text("Here's your book."),
        ])
        .prevent_stray_prompts();
    let (_, nano) = install().await?;
    link(&nano).await?;
    sandbox.write_file(&nano.sandbox, "tea.md", b"Tea").await?;

    take(&app, &nano, &microsoft.message("Send me the book")).await?;
    let last = microsoft.last();
    assert!(
        last.starts_with("Here's your book.") && last.contains("tea.md") && last.contains("?shared=1"),
        "{last}"
    );

    Ok(())
}
