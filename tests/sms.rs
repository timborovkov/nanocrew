use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::approvals;
use app::actions::chat_apps::{accounts, replies, setup};
use app::actions::nanos::open_conversation;
use app::ai::NanoAgent;
use app::models::{ApprovalMode, ChatAccount, ChatApp, ChatKind, ChatOutgoing, Did, Nano, Run, Trigger, User};
use app::services::chat_apps::Keys;
use app::services::runner::Runner;
use app::services::twilio::Keys as TwilioKeys;
use app::testing::is_logged;
use laravel::ai::Agent;
use laravel::crypt::encrypt_string;
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

const TOKEN: &str = "madeupforthesetests";
const NUMBER: &str = "+15550783881";
const ADA: &str = "+16505551234";
const STRANGER: &str = "+16505550000";

/// Nothing that looks like a real one, or nobody could push this.
fn account_sid() -> String {
    format!("AC{}", "x".repeat(32))
}

/// Pretends to be Twilio, with everything that came in, newest first.
struct Twilio {
    _http: client::HttpFake,
    inbox: Arc<Mutex<Vec<Value>>>,
    sent: Arc<Mutex<Vec<(String, String)>>>,
    looked: Arc<Mutex<u32>>,
    refusal: Arc<Mutex<Option<(u16, i64)>>>,
}

impl Twilio {
    fn start() -> Self {
        let inbox = Arc::new(Mutex::new(Vec::<Value>::new()));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let looked = Arc::new(Mutex::new(0));
        let refusal = Arc::new(Mutex::new(None));
        let (theirs, ours, looks, planned) = (inbox.clone(), sent.clone(), looked.clone(), refusal.clone());

        let http = client::fake()
            .with("api.twilio.com/*", move |request: &Request| {
                assert!(
                    request
                        .header("authorization")
                        .is_some_and(|sign_in| sign_in.starts_with("Basic "))
                );

                if let Some((status, code)) = planned.lock().expect("lock").take() {
                    return client::response().status(status).json(json!({ "code": code }));
                }

                let address = url::Url::parse(request.url()).expect("an address");
                let query: Vec<(String, String)> = address.query_pairs().into_owned().collect();
                let read = |name: &str| {
                    query
                        .iter()
                        .find(|(key, _)| key == name)
                        .map(|(_, value)| value.clone())
                };

                client::response().json(if address.path().ends_with("/IncomingPhoneNumbers.json") {
                    let found = if read("PhoneNumber").as_deref() == Some(NUMBER) {
                        json!([{ "phone_number": NUMBER, "friendly_name": "Crew", "capabilities": { "sms": true } }])
                    } else {
                        json!([])
                    };

                    json!({ "incoming_phone_numbers": found })
                } else if request.method() == "POST" {
                    let body = String::from_utf8_lossy(request.body()).into_owned();
                    let fields: Vec<(String, String)> =
                        url::form_urlencoded::parse(body.as_bytes()).into_owned().collect();
                    let read = |name: &str| fields.iter().find(|(key, _)| key == name).expect("a field").1.clone();
                    assert_eq!(read("From"), NUMBER);
                    ours.lock().expect("lock").push((read("To"), read("Body")));

                    json!({ "sid": "SM0" })
                } else {
                    *looks.lock().expect("lock") += 1;
                    let inbox = theirs.lock().expect("lock");
                    // Two on each page, to see that it turns them...
                    let page: usize = read("Page").and_then(|page| page.parse().ok()).unwrap_or(0);
                    let rest = inbox.len() > (page + 1) * 2;
                    let next = format!("/2010-04-01/Accounts/{}/Messages.json?Page={}", account_sid(), page + 1);

                    json!({
                        "messages": inbox.iter().skip(page * 2).take(2).collect::<Vec<_>>(),
                        "next_page_uri": rest.then_some(next),
                    })
                })
            })
            .prevent_stray_requests();

        Self {
            _http: http,
            inbox,
            sent,
            looked,
            refusal,
        }
    }

    fn receives(&self, from: &str, body: &str) {
        self.receives_with(from, body, "0");
    }

    fn receives_with(&self, from: &str, body: &str, pictures: &str) {
        let mut inbox = self.inbox.lock().expect("lock");
        let message = json!({
            "sid": format!("SM{}", inbox.len() + 1), "from": from, "to": NUMBER, "body": body,
            "direction": "inbound", "num_media": pictures,
            "date_created": laravel::now().timestamp().strftime("%a, %d %b %Y %H:%M:%S +0000").to_string(),
        });
        inbox.insert(0, message);
    }

    fn sent(&self) -> Vec<(String, String)> {
        self.sent.lock().expect("lock").clone()
    }

    fn last(&self) -> String {
        self.sent().pop().map(|(_, text)| text).unwrap_or_default()
    }
}

/// Take in what came and let everything come of it, until nothing is left to send.
async fn go_on(app: &Application, nano: &Nano) -> laravel::Result<()> {
    for tick in ["read-texts", "handle-chat-apps", "fetch-chat-apps", "handle-chat-apps"] {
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

    panic!("something is stuck on its way to Twilio");
}

/// The install's owner, with a nano and a number set up.
async fn install() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let mut nano = Nano::factory().of(&user).trusted().create().await?;
    update!(nano { name: "Ada".to_owned() }).await?;
    open_conversation(&nano).await?;
    let keys = Keys::Twilio(TwilioKeys {
        account: account_sid(),
        token: TOKEN.to_owned(),
        number: NUMBER.to_owned(),
        since: laravel::now().timestamp().as_second(),
    });

    create!(ChatApp {
        kind: ChatKind::Sms,
        workspace: account_sid(),
        workspace_name: "Crew",
        app: NUMBER,
        bot: NUMBER,
        encrypted_tokens: encrypt_string(&keys.write()?)?,
    })
    .await?;

    Ok((user, nano))
}

async fn link(nano: &Nano) -> laravel::Result<ChatAccount> {
    create!(ChatAccount {
        kind: ChatKind::Sms,
        user_id: nano.creator_id,
        sender: ADA,
        chat: ADA,
        name: ADA,
        nano_id: Some(nano.id),
        notices: true,
        read_up_to: "",
    })
    .await
}

async fn problem_here() -> laravel::Result<Option<String>> {
    Ok(setup::current(ChatKind::Sms).await?.expect("a number").problem)
}

fn form() -> Value {
    json!({ "account": account_sid(), "token": TOKEN, "number": "+1 (555) 078-3881" })
}

#[laravel::test]
async fn whoever_installed_it_sets_up_a_number(app: Application) -> laravel::Result<()> {
    let twilio = Twilio::start();
    let user = User::factory().create().await?;
    let save = async |form: Value| {
        app.put("/settings/messaging/apps/sms")
            .acting_as(&user)
            .form(form)
            .await
    };

    // A number that isn't theirs, one without its country, and a wrong token...
    let mut wrong = form();
    wrong["number"] = json!("+15550000000");
    save(wrong).await.assert_invalid(&["number"]);
    let mut wrong = form();
    wrong["number"] = json!("0555 078 3881");
    save(wrong).await.assert_invalid(&["number"]);
    *twilio.refusal.lock().expect("lock") = Some((401, 20_003));
    save(form()).await.assert_invalid(&["number"]);
    assert!(setup::current(ChatKind::Sms).await?.is_none());

    save(form()).await.assert_redirect_to("/settings/messaging");
    let page = app.get("/settings/messaging").acting_as(&user).await;
    page.assert_ok().assert_dont_see(TOKEN);
    page.assert_inertia()
        .equals("smsApp.number", NUMBER)
        .equals("smsApp.address", format!("sms:{NUMBER}"));

    // Nobody could have written yet...
    app.tick("read-texts").await?;
    assert_eq!(*twilio.looked.lock().expect("lock"), 0);
    assert!(is_logged(Did::ServiceSetUp).await?);

    Ok(())
}

#[laravel::test]
async fn someone_links_and_texts_their_nano(app: Application) -> laravel::Result<()> {
    let twilio = Twilio::start();
    let (user, nano) = install().await?;
    let long = format!("**It’s** done. {}", "And there is more to say. ".repeat(40));
    let _model = NanoAgent::fake().reply(long);
    let code = accounts::offer(ChatKind::Sms, &user, &app::testing::login(), &nano)
        .await?
        .code;

    twilio.receives(ADA, &format!("Link {code}"));
    go_on(&app, &nano).await?;
    assert!(twilio.last().contains("Ada answers you here from now on."));
    let account = accounts::of(ChatKind::Sms, &user).await?.expect("an account");
    assert_eq!((&*account.sender, account.notices), (ADA, false));

    twilio.receives(ADA, "/research Do it");
    go_on(&app, &nano).await?;
    go_on(&app, &nano).await?;
    let answer = twilio.last();
    assert!(answer.starts_with("It's done."), "{answer}");
    assert!(answer.contains("The rest is in the app:"));
    assert!(answer.chars().count() < 450, "{answer}");

    let runs = Run::query().get().await?;
    assert_eq!(runs.len(), 1);
    assert_eq!((runs[0].trigger, runs[0].outside), (Trigger::Sms, true));

    Ok(())
}

#[laravel::test]
async fn a_text_is_always_checked(app: Application) -> laravel::Result<()> {
    let twilio = Twilio::start();
    let (_, nano) = install().await?;
    link(&nano).await?;
    let _model = NanoAgent::fake().reply("Hello.");
    twilio.receives(ADA, "Hi");
    go_on(&app, &nano).await?;

    let run = Run::query().first_or_fail().await?;
    let person = (&run).into();
    assert_eq!(approvals::own_mode(&nano, person).await?, ApprovalMode::Never);
    assert_eq!(approvals::mode(&nano, person, Some(&run)).await?, ApprovalMode::Auto);

    Ok(())
}

#[laravel::test]
async fn strangers_cost_nothing(app: Application) -> laravel::Result<()> {
    let twilio = Twilio::start();
    let (_, nano) = install().await?;
    link(&nano).await?;

    twilio.receives(STRANGER, "Hi");
    twilio.receives(STRANGER, "link ABCDE12345");
    // Names and short codes can't be answered at all...
    twilio.receives("TWILIO", "Hi");
    twilio.receives("40404", "Hi");
    go_on(&app, &nano).await?;

    assert_eq!(twilio.sent(), []);
    assert_eq!(Run::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn it_finds_all_that_came_while_it_was_away(app: Application) -> laravel::Result<()> {
    let twilio = Twilio::start();
    let (_, nano) = install().await?;
    link(&nano).await?;

    for word in ["commands", "switch", "unlink", "help", "START"] {
        twilio.receives(ADA, word);
    }

    let _model = NanoAgent::fake().reply("Hello.");
    go_on(&app, &nano).await?;

    // Over three pages, in order. Only the app unlinks a number, and the carriers answer the last two...
    let sent: Vec<String> = twilio.sent().into_iter().map(|(_, text)| text).collect();
    assert_eq!(sent.len(), 3, "{sent:?}");
    assert!(sent[0].contains("halt"));
    assert!(sent[1].contains("Who should answer"));
    assert_eq!(sent[2], "Hello.");

    // Too old by the time it's back...
    twilio.receives(ADA, "Hi");
    app.travel(25.hours());
    go_on(&app, &nano).await?;
    assert_eq!(twilio.sent().len(), 3);

    Ok(())
}

#[laravel::test]
async fn pictures_and_trouble_are_said(app: Application) -> laravel::Result<()> {
    let twilio = Twilio::start();
    let (_, nano) = install().await?;
    link(&nano).await?;

    twilio.receives_with(ADA, "Look", "2");
    go_on(&app, &nano).await?;
    assert!(twilio.last().contains("can't take pictures"));

    *twilio.refusal.lock().expect("lock") = Some((401, 20_003));
    app.tick("read-texts").await?;
    assert!(problem_here().await?.is_some());

    app.travel(2.minutes());
    app.tick("read-texts").await?;
    assert!(problem_here().await?.is_none());

    Ok(())
}

#[laravel::test]
async fn news_is_only_a_title_and_a_link(_app: Application) -> laravel::Result<()> {
    let (user, nano) = install().await?;
    link(&nano).await?;

    replies::notify(
        (&user).into(),
        Some(&nano),
        "Ada is done",
        "What she found",
        "https://crew.test/nanos/1",
        &[],
        None,
    )
    .await?;
    let waiting = ChatOutgoing::query().first_or_fail().await?;
    assert_eq!(waiting.text, "Ada is done\nhttps://crew.test/nanos/1");

    Ok(())
}
