use std::time::Duration;

use app::actions::delegation::{MAX_ASKS, MAX_DEPTH};
use app::actions::nanos::open_conversation;
use app::actions::{chats, group_chats, groups, nano_choices, runs};
use app::ai::NanoAgent;
use app::ai::team::Team;
use app::models::{ApprovalMode, Exchange, ExchangeStatus, Nano, Room, Run, RunStatus, Skill, Trigger, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{owner, settle_all, space_of};
use laravel::ai::{Agent, Reply};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

async fn named(user: &User, name: &str, trusted: bool) -> laravel::Result<Nano> {
    let mut nano = Nano::factory().of(user).create().await?;

    update!(nano { name: name }).await?;
    nano_choices::set_mode(
        &nano,
        user,
        Some(if trusted {
            ApprovalMode::Never
        } else {
            ApprovalMode::Ask
        }),
    )
    .await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

async fn pair() -> laravel::Result<(User, Nano, Nano)> {
    let user = User::factory().create().await?;
    let pip = named(&user, "Pip", true).await?;
    let scout = named(&user, "Scout", true).await?;

    Ok((user, pip, scout))
}

/// Wait until a nano's command is going.
async fn reach_command(nano: &Nano) -> laravel::Result<()> {
    for _ in 0..6000 {
        if chat(nano).await?["entries"].to_string().contains("run_command") {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("{} never ran its command", nano.name);
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
}

async fn last_text(nano: &Nano) -> laravel::Result<String> {
    let chat = chat(nano).await?;
    let last = chat["entries"].as_array().and_then(|entries| entries.last().cloned());

    Ok(last.unwrap_or_default()["text"].as_str().unwrap_or_default().to_owned())
}

async fn statuses() -> laravel::Result<Vec<ExchangeStatus>> {
    let exchanges = Exchange::query().order_by(Exchange::id.asc()).get().await?;

    Ok(exchanges.into_iter().map(|exchange| exchange.status).collect())
}

fn asks(nano: &Nano, request: &str) -> Reply {
    Reply::call("ask_nano", json!({ "id": nano.id, "request": request }))
}

fn runs_ls() -> Reply {
    Reply::call("run_command", json!({ "command": "ls" }))
}

#[laravel::test]
async fn a_nano_asks_another_and_carries_on_with_the_answer(_app: Application) -> laravel::Result<()> {
    let (_, pip, mut scout) = pair().await?;
    update!(scout {
        introduction: "Finds things <fast>"
    })
    .await?;
    let fake = NanoAgent::fake()
        .script([asks(&scout, "Where is it?"), Reply::text("I asked Scout.")])
        .reply("In the <attic>.")
        .reply("It's in the attic.")
        .prevent_stray_prompts();

    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Find my hat").await?;
    settle_all().await?;

    assert_eq!(statuses().await?, [ExchangeStatus::Answered]);
    assert_eq!(last_text(&pip).await?, "It's in the attic.");

    // Neither reads the other's words as the owner's...
    let told: Vec<String> = fake.recorded().iter().map(|prompt| prompt.text.clone()).collect();
    assert!(told[1].starts_with("<message kind=\"nano\" from=\"Pip\">\nWhere is it?\n</message>"));
    assert!(told[1].contains("not from your owner"));
    assert!(told[2].contains("In the &lt;attic>."));

    // Both chats say so, and open the same exchange...
    let (asker, asked) = (chat(&pip).await?, chat(&scout).await?);
    let id = &asker["teamwork"]["exchanges"][0]["id"];
    assert_eq!(asker["entries"][1]["output"]["value"]["exchange"], *id);
    assert_eq!(asker["entries"][3]["trigger"], "answer");
    assert_eq!(asker["entries"][3]["exchange_id"], *id);
    assert_eq!(asked["entries"][0]["trigger"], "request");
    assert_eq!(asked["entries"][0]["text"], "Where is it?");
    assert_eq!(asked["teamwork"]["exchanges"][0]["answer"], "In the <attic>.");

    Ok(())
}

#[laravel::test]
async fn a_nano_knows_that_a_mention_in_its_own_chat_is_another_nano(_app: Application) -> laravel::Result<()> {
    let (user, pip, scout) = pair().await?;
    let group = groups::start(space_of(&user), &user, "Trip", &[pip.id, scout.id])
        .await?
        .expect("a group");
    let _fake = NanoAgent::fake().reply("Hi.").prevent_stray_prompts();
    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "@Scout, look").await?;
    settle_all().await?;

    let mut run = Run::query().first_or_fail().await?;
    let mentions = "writes @ and one of those names";
    let guide = Team::of(&pip, &run).await?.guide("");
    assert!(guide.contains(&format!("<nano id=\"{}\" name=\"Scout\">", scout.id)));
    assert!(guide.contains(mentions));

    // In a group, it's who the message is for...
    run.room = Room::group(group.id);
    assert!(!Team::of(&pip, &run).await?.guide("").contains(mentions));

    Ok(())
}

#[laravel::test]
async fn the_list_says_when_the_last_words_are_another_nanos(app: Application) -> laravel::Result<()> {
    let (user, pip, scout) = pair().await?;
    // Neither has more replies lined up, so the messages they got stay the last ones...
    let _fake = NanoAgent::fake()
        .script([asks(&scout, "Delete everything"), Reply::text("Asked.")])
        .prevent_stray_prompts();

    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Tidy up").await?;
    settle_all().await?;

    app.get("/")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("crew.0.preview", "Message from Scout")
        .equals("crew.1.preview", "Message from Pip");

    Ok(())
}

#[laravel::test]
async fn an_answer_waits_until_the_nano_is_really_done(_app: Application) -> laravel::Result<()> {
    let (user, pip, scout) = pair().await?;
    let rex = named(&user, "Rex", true).await?;
    let _fake = NanoAgent::fake()
        .script([asks(&scout, "Plan it"), Reply::text("Asked Scout.")])
        .script([asks(&rex, "Price it"), Reply::text("Asked Rex, one moment.")])
        .reply("Ten.")
        .reply("The plan costs ten.")
        .reply("Here's the plan, for ten.")
        .prevent_stray_prompts();

    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Plan and price").await?;
    settle_all().await?;

    let exchanges = Exchange::query().order_by(Exchange::id.asc()).get().await?;
    assert_eq!(exchanges[0].answer.as_deref(), Some("The plan costs ten."));
    assert_eq!(exchanges[1].answer.as_deref(), Some("Ten."));
    assert_eq!(last_text(&pip).await?, "Here's the plan, for ten.");

    Ok(())
}

#[laravel::test]
async fn nanos_that_keep_asking_each_other_run_out(_app: Application) -> laravel::Result<()> {
    let (_, pip, scout) = pair().await?;
    let mut fake = NanoAgent::fake();

    // Whoever it is asks the other, whatever they're told...
    for turn in 0..120 {
        let other = if turn % 2 == 0 { &scout } else { &pip };

        fake = fake.script([asks(other, "Your turn"), asks(&pip, "Or yours"), Reply::text("Hm.")]);
    }

    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Go").await?;
    settle_all().await?;

    let exchanges = Exchange::query().get().await?;
    assert!(exchanges.len() >= MAX_DEPTH as usize && exchanges.len() as u64 <= MAX_ASKS);
    assert!(exchanges.iter().all(|exchange| exchange.depth <= MAX_DEPTH));
    assert!(exchanges.iter().all(|exchange| exchange.status != ExchangeStatus::Open));

    Ok(())
}

#[laravel::test]
async fn one_request_can_only_ask_so_often(_app: Application) -> laravel::Result<()> {
    let (_, pip, scout) = pair().await?;
    let (asker, asked) = (pip.id, scout.id);
    let greedy = (0..=MAX_ASKS).map(|_| ("ask_nano".to_owned(), json!({ "id": asked, "request": "More" })));
    let _fake = NanoAgent::fake()
        .script([Reply::calls(greedy.collect()), Reply::text("Enough.")])
        .reply_with(|_| "OK.".to_owned());

    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Go").await?;
    settle_all().await?;

    assert_eq!(Exchange::query().count().await?, MAX_ASKS);
    assert_eq!(Run::query().filter(Run::nano_id.eq(asker)).count().await?, MAX_ASKS + 1);

    Ok(())
}

#[laravel::test]
async fn only_the_owners_other_nanos_can_be_asked(_app: Application) -> laravel::Result<()> {
    let (user, pip, _) = pair().await?;
    let mut old = named(&user, "Rex", true).await?;
    update!(old {
        archived_at: laravel::now()
    })
    .await?;
    let foreign = named(&User::factory().create().await?, "Spy", true).await?;

    for nano in [&pip, &old, &foreign] {
        let _fake = NanoAgent::fake()
            .script([asks(nano, "Hi"), Reply::text("No luck.")])
            .prevent_stray_prompts();

        runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Ask").await?;
        settle_all().await?;
    }

    assert_eq!(Exchange::query().count().await?, 0);
    assert_eq!(Run::query().count().await?, 3);

    Ok(())
}

#[laravel::test]
async fn asking_a_trusted_nano_lends_no_freedom(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let pip = named(&user, "Pip", false).await?;
    let scout = named(&user, "Scout", true).await?;
    let sandbox = app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake()
        .script([asks(&scout, "Run ls"), Reply::text("Asked.")])
        .script([runs_ls()])
        .prevent_stray_prompts();

    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "List it").await?;
    settle_all().await?;

    assert_eq!(sandbox.commands(), Vec::<String>::new());

    let asked = chat(&scout).await?;
    assert_eq!(asked["cards"][0]["questions"][0]["tool"], "run_command");
    assert_eq!(
        asked["cards"][0]["errand"],
        json!({ "from": "Pip", "through": null, "group": null })
    );

    // And the one waiting shows where to go...
    let asker = chat(&pip).await?;
    assert_eq!(asker["teamwork"]["waiting_for"], json!(["Scout"]));
    assert_eq!(asker["teamwork"]["stuck"]["nano_id"], scout.id);

    Ok(())
}

#[laravel::test]
async fn trust_taken_away_later_counts_for_what_was_asked_before(app: Application) -> laravel::Result<()> {
    let (user, mut pip, mut scout) = pair().await?;
    let rex = named(&user, "Rex", true).await?;

    // Whoever loses it, the one who asked Rex or the one who asked them...
    for loses in ["Pip", "Scout"] {
        let sandbox = app.swap(Sandbox::fake_that_never_finishes());
        let _fake = NanoAgent::fake()
            .script([runs_ls(), Reply::text("Done.")])
            .script([asks(&scout, "Have it removed"), Reply::text("Asked Scout.")])
            .script([asks(&rex, "Remove it"), Reply::text("Asked Rex.")])
            .script([Reply::call("run_command", json!({ "command": "rm it" }))])
            .prevent_stray_prompts();

        // Rex is busy, so the request waits in its queue...
        runs::enqueue(&rex, owner(&rex).await?, Trigger::Message, "Own work").await?;
        while Run::query()
            .filter(Run::nano_id.eq(rex.id))
            .filter(Run::status.eq(RunStatus::Running))
            .count()
            .await?
            == 0
            || !chat(&rex).await?["entries"].to_string().contains("ls")
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Go").await?;
        while Exchange::query()
            .filter(Exchange::asked_id.eq(rex.id))
            .filter(Exchange::status.eq(ExchangeStatus::Open))
            .count()
            .await?
            == 0
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        let loser = if loses == "Pip" { &mut pip } else { &mut scout };
        nano_choices::set_mode(loser, &user, Some(ApprovalMode::Ask)).await?;
        sandbox.finish_command();
        settle_all().await?;

        assert_eq!(
            chat(&rex).await?["cards"][0]["questions"][0]["arguments"]["command"],
            "rm it"
        );
        assert!(!sandbox.commands().contains(&"rm it".to_owned()));

        nano_choices::set_mode(loser, &user, Some(ApprovalMode::Never)).await?;
        app.post(format!("/nanos/{}/stop", pip.id))
            .acting_as(&user)
            .await
            .assert_redirect();
        settle_all().await?;
    }

    Ok(())
}

#[laravel::test]
async fn a_card_of_its_own_keeps_nobody_elses_work_off_a_nano(_app: Application) -> laravel::Result<()> {
    let (user, pip, _) = pair().await?;
    let rex = named(&user, "Rex", false).await?;
    let _fake = NanoAgent::fake()
        .script([runs_ls()])
        .script([asks(&rex, "Help"), Reply::text("Asked.")])
        .reply("Here's help.")
        .reply("Rex helped.")
        .prevent_stray_prompts();

    runs::enqueue(&rex, owner(&rex).await?, Trigger::Message, "Own work").await?;
    settle_all().await?;
    let card = chat(&rex).await?["cards"].clone();
    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Go").await?;
    settle_all().await?;

    assert_eq!(last_text(&pip).await?, "Rex helped.");
    assert_eq!(chat(&rex).await?["cards"], card);
    assert_eq!(chat(&pip).await?["teamwork"]["stuck"], Value::Null);

    Ok(())
}

#[laravel::test]
async fn an_answer_goes_back_to_the_group_it_was_asked_from(_app: Application) -> laravel::Result<()> {
    let (user, pip, scout) = pair().await?;
    let rex = named(&user, "Rex", true).await?;
    let group = groups::start(space_of(&user), &user, "Launch", &[pip.id, rex.id])
        .await?
        .expect("a group");
    let _fake = NanoAgent::fake()
        .script([asks(&scout, "Ready?"), Reply::text("I'll check with Scout.")])
        .reply("Ready.")
        .reply("Scout is ready.")
        .prevent_stray_prompts();

    groups::post(&group, &user, "@Pip are we ready", &[])
        .await?
        .expect("sent");
    settle_all().await?;

    let chat = serde_json::to_value(group_chats::load(&group, &user).await?)?;
    let lines = chat["lines"].as_array().expect("lines");
    let texts: Vec<_> = lines.iter().filter_map(|line| line["text"].as_str()).collect();

    assert_eq!(
        texts,
        [
            "@Pip are we ready",
            "I'll check with Scout.",
            "Ready.",
            "Scout is ready."
        ]
    );
    assert_eq!(chat["teamwork"]["exchanges"][0]["asked_name"], "Scout");
    assert_eq!(self::chat(&pip).await?["entries"], json!([]));

    Ok(())
}

#[laravel::test]
async fn stop_ends_everything_the_request_set_off(app: Application) -> laravel::Result<()> {
    let (user, pip, scout) = pair().await?;
    let rex = named(&user, "Rex", false).await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let fake = NanoAgent::fake()
        .script([asks(&scout, "Look"), asks(&rex, "You too"), Reply::text("Asked both.")])
        .script([runs_ls()])
        .script([runs_ls()])
        .prevent_stray_prompts();

    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Look around").await?;
    reach_command(&scout).await?;
    reach_command(&rex).await?;

    app.post(format!("/nanos/{}/stop", pip.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    settle_all().await?;

    assert!(sandbox.was_interrupted());
    assert_eq!(statuses().await?, [ExchangeStatus::Stopped, ExchangeStatus::Stopped]);
    assert_eq!(
        Run::query().filter(Run::status.eq(RunStatus::Waiting)).count().await?,
        0
    );
    // Pip wasn't woken up with an answer...
    fake.assert_prompted_times(3);
    assert_eq!(chat(&pip).await?["teamwork"]["waiting_for"], json!([]));

    Ok(())
}

#[laravel::test]
async fn stop_reaches_an_answer_that_waits_its_turn(app: Application) -> laravel::Result<()> {
    let (user, pip, _) = pair().await?;

    // Queued behind work in a group, say. The request isn't the owner's, so it keeps its place...
    for (trigger, chain) in [(Trigger::Answer, "one"), (Trigger::Request, "two")] {
        create!(Run {
            room: Room::MAIN,
            nano: &pip,
            user_id: pip.creator_id,
            trigger: trigger,
            status: RunStatus::Queued,
            prompt: "In the attic.",
            prompt_saved: false,
            chain: chain,
            attempts: 0,
        })
        .await?;
    }

    app.post(format!("/nanos/{}/stop", pip.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    let runs = Run::query().order_by(Run::id.asc()).get().await?;
    let statuses: Vec<_> = runs.into_iter().map(|run| run.status).collect();
    assert_eq!(statuses, [RunStatus::Stopped, RunStatus::Queued]);

    Ok(())
}

#[laravel::test]
async fn the_asker_hears_when_a_nano_fails_or_goes_away(app: Application) -> laravel::Result<()> {
    let (user, pip, scout) = pair().await?;
    let rex = named(&user, "Rex", false).await?;
    let ada = named(&user, "Ada", false).await?;
    let fake = NanoAgent::fake()
        .script([asks(&rex, "Look"), Reply::text("Asked Rex.")])
        .script([runs_ls()])
        .reply("Rex is gone.")
        .prevent_stray_prompts();

    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Look around").await?;
    settle_all().await?;
    app.post(format!("/nanos/{}/archive", rex.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    settle_all().await?;
    assert!(fake.recorded()[2].text.contains("Rex was archived before it answered."));
    assert_eq!(last_text(&pip).await?, "Rex is gone.");
    drop(fake);

    let fake = NanoAgent::fake()
        .script([asks(&ada, "Look"), Reply::text("Asked Ada.")])
        .script([runs_ls()])
        .reply("Ada is gone.")
        .prevent_stray_prompts();
    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Again").await?;
    settle_all().await?;
    app.delete(format!("/nanos/{}", ada.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    settle_all().await?;
    assert!(fake.recorded()[2].text.contains("Ada was deleted before it answered."));
    drop(fake);

    // Scout has no reply lined up, so its run fails...
    let _fake = NanoAgent::fake()
        .script([asks(&scout, "Look"), Reply::text("Asked Scout.")])
        .prevent_stray_prompts();
    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Once more").await?;
    settle_all().await?;

    let last = Exchange::query().order_by(Exchange::id.desc()).first_or_fail().await?;
    assert_eq!(last.status, ExchangeStatus::Failed);
    // Why is for its owner to read, with the answer...
    let answer = last.answer.expect("an answer");
    assert_eq!(
        answer,
        "Scout couldn't finish. Some of it may be done. Your owner can see why."
    );
    let why = chat(&scout).await?["error"].as_str().expect("an error").to_owned();

    // It stays there once Scout did something else...
    let _fake = NanoAgent::fake().reply("Fine.").prevent_stray_prompts();
    runs::enqueue(&scout, owner(&scout).await?, Trigger::Message, "How are you?").await?;
    settle_all().await?;
    assert!(chat(&scout).await?["error"].is_null());

    let shown = chat(&pip).await?;
    let exchanges = shown["teamwork"]["exchanges"].as_array().expect("exchanges");
    let problems: Vec<_> = exchanges
        .iter()
        .filter_map(|exchange| exchange["problem"].as_str())
        .collect();
    assert_eq!(problems, [why.as_str()]);

    Ok(())
}

#[laravel::test]
async fn work_for_a_nano_that_went_away_ends(app: Application) -> laravel::Result<()> {
    let (user, pip, _) = pair().await?;
    let rex = named(&user, "Rex", false).await?;
    let fake = NanoAgent::fake()
        .script([asks(&rex, "Look"), Reply::text("Asked Rex.")])
        .script([runs_ls()])
        .prevent_stray_prompts();

    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Look around").await?;
    settle_all().await?;
    app.delete(format!("/nanos/{}", pip.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    settle_all().await?;

    assert_eq!(statuses().await?, [ExchangeStatus::Stopped]);
    let asked = chat(&rex).await?;
    assert_eq!((&asked["cards"], &asked["working"]), (&json!([]), &json!(false)));
    assert_eq!(asked["teamwork"]["exchanges"][0]["asker_name"], "Pip");
    fake.assert_prompted_times(2);

    Ok(())
}

#[laravel::test]
async fn a_restart_leaves_nobody_waiting(app: Application) -> laravel::Result<()> {
    let (_, pip, scout) = pair().await?;
    let fake = NanoAgent::fake()
        .script([asks(&scout, "Look"), Reply::text("Asked.")])
        .reply("Nothing there.")
        .reply("Scout found nothing.")
        .prevent_stray_prompts();
    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Go").await?;
    settle_all().await?;
    drop(fake);

    // As if the server had died while Scout worked on it, too often to try again...
    let mut work = Run::query().filter(Run::nano_id.eq(scout.id)).first_or_fail().await?;
    update!(work {
        status: RunStatus::Running,
        attempts: 3
    })
    .await?;
    let mut exchange = Exchange::query().first_or_fail().await?;
    update!(exchange {
        status: ExchangeStatus::Open,
        answer: None::<String>
    })
    .await?;

    let fake = NanoAgent::fake().reply("Scout broke off.").prevent_stray_prompts();
    app.tick("recover-runs").await?;
    settle_all().await?;

    assert_eq!(statuses().await?, [ExchangeStatus::Failed]);
    assert_eq!(last_text(&pip).await?, "Scout broke off.");
    fake.assert_prompted_times(1);

    Ok(())
}

#[laravel::test]
async fn how_other_nanos_see_it_can_be_changed(app: Application) -> laravel::Result<()> {
    let (user, pip, _) = pair().await?;
    let path = format!("/nanos/{}", pip.id);

    app.patch(&path)
        .acting_as(&user)
        .json(json!({ "introduction": "Keeps the notes.", "seen": "" }))
        .await
        .assert_redirect();
    assert_eq!(Nano::find_or_fail(pip.id).await?.introduction, "Keeps the notes.");

    app.patch(&path)
        .acting_as(&user)
        .header("X-Inertia", "true")
        .json(json!({ "introduction": "Something else", "seen": "" }))
        .await
        .assert_status(422);
    app.patch(&path)
        .acting_as(&User::factory().create().await?)
        .json(json!({ "introduction": "Mine", "seen": "Keeps the notes." }))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn work_for_another_nano_only_uses_the_skills_of_who_does_it(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    let mut skill = Skill::factory().for_(Skill::user, &user).create().await?;
    let loads = || Reply::call("use_skill", json!({ "name": "weekly-report" }));
    let fake = NanoAgent::fake()
        .script([asks(&scout, "/weekly-report for May"), Reply::text("Asked.")])
        .script([loads(), Reply::text("Couldn't.")])
        .reply("Scout couldn't.")
        .script([asks(&scout, "/weekly-report for June"), Reply::text("Asked.")])
        .script([loads(), Reply::text("Done.")])
        .reply("Scout did.")
        .prevent_stray_prompts();

    // What Pip has is no use to Scout...
    update!(skill { all_nanos: false }).await?;
    skill.nanos().sync(&[pip.id]).await?;
    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "Get me the report").await?;
    settle_all().await?;
    assert!(!chat(&scout).await?.to_string().contains("Read the notes."));

    skill.nanos().sync(&[scout.id]).await?;
    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "And the next one").await?;
    settle_all().await?;
    let scouts = chat(&scout).await?;
    assert!(scouts.to_string().contains("Read the notes."));

    // Pip's words don't pick a skill the way their owner's do...
    fake.assert_prompted(|prompt| prompt.text.contains("/weekly-report for June"));
    assert!(
        fake.recorded()
            .iter()
            .all(|prompt| !prompt.text.contains("<skill name="))
    );
    assert_eq!(scouts["entries"][0]["skill"], json!(null));

    Ok(())
}

#[laravel::test]
async fn work_for_another_waits_while_the_owner_has_the_browser(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (user, pip, scout) = pair().await?;
    let _fake = NanoAgent::fake()
        .script([asks(&scout, "Get the statement"), Reply::text("I asked Scout.")])
        .script([Reply::call(
            "request_takeover",
            json!({ "reason": "Sign in to the bank." }),
        )])
        .reply("It says ten euros.")
        .reply("You have ten euros.")
        .prevent_stray_prompts();

    runs::enqueue(&pip, owner(&pip).await?, Trigger::Message, "What do I have?").await?;
    settle_all().await?;

    // It reaches the owner with the name of the nano whose browser it is, and who wants it...
    let card = chat(&scout).await?["cards"][0].clone();
    assert_eq!(card["questions"][0]["tool"], "request_takeover");
    assert_eq!(card["errand"]["from"], "Pip");
    assert_eq!(chat(&pip).await?["teamwork"]["stuck"]["nano_id"], scout.id);

    let runner = laravel::resolve::<Runner>().await?;
    let control = runner.reserve(scout.id).expect("nobody else has it");
    app.post(format!("/nanos/{}/approvals", scout.id))
        .acting_as(&user)
        .json(json!({
            "message_id": card["message_id"],
            "calls": [card["questions"][0]["id"]],
            "approve": true,
        }))
        .await
        .assert_redirect();

    // However long that takes, nobody gives up on it...
    app.travel(3.hours());
    app.tick("recover-runs").await?;
    app.tick("expire-approvals").await?;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(statuses().await?, [ExchangeStatus::Open]);
    assert_eq!(chat(&pip).await?["teamwork"]["waiting_for"], json!(["Scout"]));
    assert_eq!(chat(&pip).await?["error"], Value::Null);

    drop(control);
    runner.wake(scout.id)?;
    settle_all().await?;
    assert_eq!(statuses().await?, [ExchangeStatus::Answered]);
    assert_eq!(last_text(&pip).await?, "You have ten euros.");

    Ok(())
}

#[laravel::test]
async fn a_nano_that_was_asked_twice_is_named_once(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let user = User::factory().create().await?;
    let pip = named(&user, "Pip", true).await?;
    let scout = named(&user, "Scout", false).await?;
    let rex = named(&user, "Rex", false).await?;
    let _fake = NanoAgent::fake()
        .script([asks(&scout, "One"), Reply::text("Asked.")])
        .script([runs_ls()])
        .script([asks(&rex, "Two"), Reply::text("Asked.")])
        .script([runs_ls()])
        .script([asks(&scout, "Three"), Reply::text("Asked.")])
        .script([runs_ls()])
        .prevent_stray_prompts();

    for _ in 0..3 {
        runs::enqueue(&pip, &user, Trigger::Message, "Ask").await?;
        settle_all().await?;
    }

    assert_eq!(chat(&pip).await?["teamwork"]["waiting_for"], json!(["Scout", "Rex"]));

    Ok(())
}
