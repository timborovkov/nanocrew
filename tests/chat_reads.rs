//! What stands out in the list because someone hasn't read it yet.

#[path = "support/browser.rs"]
mod browser;

use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{chat_reads, groups, members, quiet_chats, routine_runs, runs};
use app::ai::NanoAgent;
use app::models::{ChatId, ChatRead, Nano, Run, RunStatus, SpaceMember, Trigger, User};
use app::testing::{join, settle, settle_all};
use laravel::ai::{Agent, Reply};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::time::timeout;

use browser::Browser;

async fn nano() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;

    Ok((user, nano))
}

async fn work(nano: &Nano, user: &User) -> laravel::Result<()> {
    runs::enqueue(nano, user, Trigger::Message, "Go on").await?;

    settle(nano).await
}

/// Whether the list says so, as the page gets it.
async fn is_unread(app: &Application, user: &User, chat: &str) -> bool {
    // In the space of this nano, which isn't the one they opened last for everyone. Only watching it reads it...
    let nano = Nano::query().first_or_fail().await.expect("a nano");
    let page = app.get(format!("/nanos/{}", nano.id)).acting_as(user).await;
    let page = page.assert_inertia();

    page.prop(&format!("{chat}.0.unread"))
        .and_then(Value::as_bool)
        .expect("a chat")
}

#[laravel::test]
async fn an_answer_is_unread_until_someone_looks(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().reply_with(|_| "Done.".to_owned());
    let (ann, nano) = nano().await?;
    let ben = User::factory().create().await?;
    join(&ben, nano.space_id).await?;
    let chat = ChatId::Nano(nano.id);
    assert!(!is_unread(&app, &ann, "crew").await);

    work(&nano, &ann).await?;
    assert!(is_unread(&app, &ann, "crew").await);

    // Each of them has read what they looked at themselves...
    chat_reads::read(chat, nano.space_id, &ann).await?;
    assert!(!is_unread(&app, &ann, "crew").await);
    assert!(is_unread(&app, &ben, "crew").await);

    work(&nano, &ann).await?;
    assert!(is_unread(&app, &ann, "crew").await);

    chat_reads::read(chat, nano.space_id, &ann).await?;
    chat_reads::read(chat, nano.space_id, &ben).await?;
    assert_eq!(ChatRead::query().count().await?, 2);

    // Whoever leaves takes that along...
    let member = SpaceMember::query()
        .filter(SpaceMember::user_id.eq(ben.id) & SpaceMember::space_id.eq(nano.space_id))
        .first_or_fail()
        .await?;
    members::remove(&member, &ann).await?;
    assert_eq!(ChatRead::query().pluck(ChatRead::user_id).await?, [ann.id]);

    Ok(())
}

#[laravel::test]
async fn work_that_failed_is_unread_for_whoever_it_was_for(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().prevent_stray_prompts();
    let (ann, nano) = nano().await?;
    let ben = User::factory().create().await?;
    join(&ben, nano.space_id).await?;

    work(&nano, &ann).await?;

    assert_eq!(Run::query().first_or_fail().await?.status, RunStatus::Failed);
    assert!(is_unread(&app, &ann, "crew").await);
    assert!(!is_unread(&app, &ben, "crew").await);
    chat_reads::read(ChatId::Nano(nano.id), nano.space_id, &ann).await?;
    assert!(!is_unread(&app, &ann, "crew").await);

    Ok(())
}

#[laravel::test]
async fn what_a_nano_says_while_it_works_can_wait(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().reply("I’ll have a look.").prevent_stray_prompts();
    let (ann, nano) = nano().await?;
    work(&nano, &ann).await?;

    for (status, unread) in [
        (RunStatus::Running, false),
        (RunStatus::Waiting, false),
        (RunStatus::Completed, true),
    ] {
        Run::query().update().status(status).await?;
        assert_eq!(is_unread(&app, &ann, "crew").await, unread, "{status:?}");
    }

    Ok(())
}

#[laravel::test]
async fn looking_back_at_a_chat_is_nothing_to_read(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake()
        .script([
            Reply::text("Done."),
            Reply::call("remember", json!({ "fact": "They like tea." })),
            Reply::text("I’ll remember that."),
        ])
        .prevent_stray_prompts();
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&nano).await?;
    work(&nano, &user).await?;
    chat_reads::read(ChatId::Nano(nano.id), nano.space_id, &user).await?;

    quiet_chats::look_back(&nano, &user, Trigger::Learning).await?;
    settle(&nano).await?;

    assert_eq!(Run::query().count().await?, 2);
    assert!(!is_unread(&app, &user, "crew").await);

    Ok(())
}

#[laravel::test]
async fn a_group_is_unread_too(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().reply_with(|_| "Hello.".to_owned());
    let (user, nano) = nano().await?;
    let other = Nano::factory().of(&user).create().await?;
    open_conversation(&other).await?;
    let group = groups::start(nano.space_id, &user, "Shop", &[nano.id, other.id])
        .await?
        .expect("a group");
    assert!(!is_unread(&app, &user, "groups").await);

    app.post(format!("/groups/{}/messages", group.id))
        .acting_as(&user)
        .json(json!({ "message": "Hi all" }))
        .await
        .assert_redirect();
    settle_all().await?;
    assert!(is_unread(&app, &user, "groups").await);
    // What they said there isn't in their own chats...
    assert!(!is_unread(&app, &user, "crew").await);

    chat_reads::read(ChatId::Group(group.id), group.space_id, &user).await?;
    assert!(!is_unread(&app, &user, "groups").await);

    Ok(())
}

#[laravel::test]
async fn a_failure_stays_unread_when_other_work_follows(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let model = NanoAgent::fake().prevent_stray_prompts();
    work(&nano, &user).await?;
    drop(model);

    // Like a routine that has nothing to report...
    let _model = NanoAgent::fake().reply("NO_RESPONSE").prevent_stray_prompts();
    work(&nano, &user).await?;
    let later = Run::query().order_by(Run::id.desc()).first_or_fail().await?;
    routine_runs::hush(&later, &nano).await?;

    assert_eq!(later.status, RunStatus::Completed);
    assert_eq!(Run::query().count().await?, 2);
    assert!(is_unread(&app, &user, "crew").await);

    Ok(())
}

#[laravel::test]
async fn a_question_without_words_is_unread(app: Application) -> laravel::Result<()> {
    let ask = json!({ "question": "Which colour?", "options": [{ "label": "Red" }, { "label": "Blue" }] });
    let _model = NanoAgent::fake()
        .script([Reply::call("ask_question", ask), Reply::text("NO_RESPONSE")])
        .prevent_stray_prompts();
    let (user, nano) = nano().await?;

    work(&nano, &user).await?;

    assert_eq!(Run::query().first_or_fail().await?.status, RunStatus::Completed);
    assert!(is_unread(&app, &user, "crew").await);

    Ok(())
}

#[laravel::test]
async fn work_that_failed_in_a_group_is_unread(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().prevent_stray_prompts();
    let (user, nano) = nano().await?;
    let other = Nano::factory().of(&user).create().await?;
    open_conversation(&other).await?;
    let group = groups::start(nano.space_id, &user, "Shop", &[nano.id, other.id])
        .await?
        .expect("a group");

    app.post(format!("/groups/{}/messages", group.id))
        .acting_as(&user)
        .json(json!({ "message": "Hi all" }))
        .await
        .assert_redirect();
    settle_all().await?;

    assert!(is_unread(&app, &user, "groups").await);
    assert!(!is_unread(&app, &user, "crew").await);
    chat_reads::read(ChatId::Group(group.id), group.space_id, &user).await?;
    assert!(!is_unread(&app, &user, "groups").await);

    Ok(())
}

#[laravel::test]
async fn what_someone_read_while_a_nano_worked_stays_read(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().reply("All of it.").prevent_stray_prompts();
    let (user, nano) = nano().await?;
    work(&nano, &user).await?;
    Run::query().update().status(RunStatus::Running).await?;

    chat_reads::read(ChatId::Nano(nano.id), nano.space_id, &user).await?;
    Run::query().update().status(RunStatus::Stopped).await?;

    assert!(!is_unread(&app, &user, "crew").await);

    Ok(())
}

#[laravel::test]
async fn an_archived_chat_can_be_read(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().reply("Done.").prevent_stray_prompts();
    let (user, nano) = nano().await?;
    work(&nano, &user).await?;
    let archive = format!("/nanos/{}/archive", nano.id);

    app.post(&archive).acting_as(&user).await.assert_redirect();
    app.post(format!("/nanos/{}/read", nano.id))
        .acting_as(&user)
        .await
        .assert_no_content();
    app.delete(&archive).acting_as(&user).await.assert_redirect();

    assert!(!is_unread(&app, &user, "crew").await);

    Ok(())
}

#[laravel::test]
async fn only_a_page_that_answers_has_read_a_chat(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().reply_with(|_| "Done.".to_owned());
    let (user, nano) = nano().await?;
    work(&nano, &user).await?;

    let mut there = Browser::new(&app);
    there.log_in(&user).await;
    let mut open = there
        .open(&format!("/nanos/{}/watch", nano.id), "Connection: close\r\n")
        .await;
    hear_news(&mut open).await;
    assert!(is_unread(&app, &user, "crew").await);

    let read = format!("/nanos/{}/read", nano.id);
    there.post(&read, json!({})).await.assert_no_content();
    assert!(!is_unread(&app, &user, "crew").await);

    // The connection is still open, but nobody says that this arrived...
    work(&nano, &user).await?;
    hear_news(&mut open).await;
    assert!(is_unread(&app, &user, "crew").await);

    Ok(())
}

async fn hear_news(stream: &mut TcpStream) {
    let hears = async {
        let (mut heard, mut some) = (String::new(), [0; 512]);

        while !heard.contains("event: news") {
            let read = stream.read(&mut some).await.expect("more");
            assert_ne!(read, 0, "it goes on");
            heard.push_str(&String::from_utf8_lossy(&some[..read]));
        }
    };

    timeout(Duration::from_secs(5), hears).await.expect("news");
}
