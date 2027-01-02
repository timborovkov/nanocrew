use app::actions::approvals::Gate;
use app::actions::edited_calls::Edit;
use app::actions::nanos::open_conversation;
use app::actions::{chats, keychain, payment_cards, runs};
use app::ai::{Abilities, NanoAgent};
use app::models::{
    ApprovalMode, ApprovalRule, Effect, Nano, Payment, PaymentCard, PaymentStatus, Person, Question, RuleKind, Run,
    RunStatus, Trigger, User,
};
use app::services::sandbox::{self, HIDDEN_CARD, Page, Sandbox, ScreenOf};
use app::testing::{owner, settle};
use laravel::ai::{self, Agent, Reply};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

#[path = "support/browser.rs"]
mod browser;

use browser::Browser;

/// Made up for tests. No bank has it.
const NUMBER: &str = "4242424242424242";
/// Starts with a zero, as no number does, so how long something took is never taken for it.
const CODE: &str = "037";
const SHOP: &str = "https://shop.example";

async fn nano(mode: ApprovalMode) -> laravel::Result<(User, Nano)> {
    let mut user = User::factory().create().await?;
    update!(user { approval_mode: mode }).await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;

    Ok((user, nano))
}

fn new_card() -> Value {
    json!({
        "name": "Shopping",
        "number": "4242 4242 4242 4242",
        "expiry": "04/99",
        "holder": "Ada Lovelace",
        "all_nanos": true,
        "nano_ids": [],
    })
}

async fn saved(app: &Application, user: &User) -> laravel::Result<PaymentCard> {
    app.post("/settings/payment-cards")
        .acting_as(user)
        .json(new_card())
        .await
        .assert_redirect_to("/settings/keychain");

    PaymentCard::query()
        .filter(PaymentCard::user_id.eq(user.id))
        .order_by(PaymentCard::id.desc())
        .first_or_fail()
        .await
}

fn checkout() -> Page {
    Page {
        address: format!("{SHOP}/checkout"),
        title: "Checkout".to_owned(),
        controls: "- textbox \"Card number\" [ref=e1]\n- textbox \"Expires\" [ref=e2]\n- textbox \"CVC\" [ref=e3]\n\
                   - button \"Pay €23.90\" [ref=e4]"
            .to_owned(),
        text: "Tea €19.00\nShipping €4.90\nTotal €23.90".to_owned(),
        ..Page::default()
    }
}

fn pay_with(card: u64, change: impl FnOnce(&mut Value)) -> Reply {
    let mut call = json!({
        "card": card,
        "site": SHOP,
        "amount": "€23.90",
        "purchase": "Tea for the office",
        "fields": [
            { "target": "e1", "label": "Card number", "what": "number" },
            { "target": "e2", "label": "Expires", "what": "expiry" },
            { "target": "e3", "label": "CVC", "what": "security_code" },
        ],
        "button": { "target": "e4", "label": "Pay €23.90" },
    });
    change(&mut call);

    Reply::call("pay", call)
}

fn pay(card: u64) -> Reply {
    pay_with(card, |_| {})
}

async fn say(nano: &Nano, message: &str) -> laravel::Result<()> {
    runs::enqueue(nano, owner(nano).await?, Trigger::Message, message).await?;

    settle(nano).await
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
}

async fn status(nano: &Nano) -> laravel::Result<RunStatus> {
    let run = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.desc())
        .first_or_fail()
        .await?;

    Ok(run.status)
}

async fn on_card(nano: &Nano) -> laravel::Result<Value> {
    let chat = chat(nano).await?;
    let card = &chat["cards"][0];
    let calls: Vec<_> = card["questions"]
        .as_array()
        .expect("a card")
        .iter()
        .map(|call| call["id"].clone())
        .collect();

    Ok(json!({ "message_id": card["message_id"], "calls": calls }))
}

/// Say that this person paid there before, so they don't have to show who they are.
async fn paid_before(user: &User, nano: Option<&Nano>) -> laravel::Result<Payment> {
    create!(Payment {
        user_id: user.id,
        nano_id: nano.map(|nano| nano.id),
        chain: "before",
        site: SHOP,
        card: "Shopping (Visa 4242)",
        amount: "€5",
        purchase: "Coffee",
        status: PaymentStatus::Pressed,
    })
    .await
}

async fn agree(app: &Application, user: &User, nano: &Nano, code: Option<&str>) -> laravel::Result<TestResponse> {
    let mut given = on_card(nano).await?;
    given["security_code"] = json!(code);
    let answered = app
        .post(format!("/nanos/{}/payments", nano.id))
        .acting_as(user)
        .json(&given)
        .await;
    settle(nano).await?;

    Ok(answered)
}

#[laravel::test]
async fn a_card_is_saved_encrypted_and_never_comes_back(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(ApprovalMode::Ask).await?;
    let (_, stranger) = self::nano(ApprovalMode::Ask).await?;
    let mut given = new_card();
    given["all_nanos"] = json!(false);
    given["nano_ids"] = json!([nano.id, stranger.id]);

    app.post("/settings/payment-cards")
        .acting_as(&user)
        .json(&given)
        .await
        .assert_redirect();
    let card = PaymentCard::query().first_or_fail().await?;
    assert_eq!((card.brand.as_str(), card.last_four.as_str()), ("Visa", "4242"));
    assert!(!card.encrypted_details.contains(NUMBER));

    let page = app.get("/settings/keychain").acting_as(&user).await.text();
    assert!(page.contains("Shopping") && !page.contains("42424242") && !page.contains("Lovelace"));
    assert!(!page.contains("encrypted_"), "{page}");

    // Someone else's nano was left out...
    assert_eq!(payment_cards::usable(&nano, Person::from(&user)).await?.len(), 1);
    assert_eq!(
        serde_json::to_value(payment_cards::cards(&user).await?)?[0]["nano_ids"],
        json!([nano.id])
    );
    let other = Nano::factory().of(&user).create().await?;
    assert!(payment_cards::usable(&other, Person::from(&user)).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn what_is_no_card_is_not_saved(app: Application) -> laravel::Result<()> {
    let (user, _) = nano(ApprovalMode::Ask).await?;

    for (field, value) in [
        ("name", ""),
        ("name", "4242 4242 4242 4242"),
        ("number", "4242 4242 4242 4241"),
        ("number", "hello"),
        ("expiry", "13/99"),
        ("expiry", "01/20"),
        ("holder", ""),
        ("holder", "4242424242424242"),
    ] {
        let mut given = new_card();
        given[field] = json!(value);
        let answer = app.post("/settings/payment-cards").acting_as(&user).json(&given).await;
        assert!(!answer.text().contains("42424242"), "{field}");
        answer.assert_status(422);
    }

    assert_eq!(PaymentCard::query().count().await?, 0);

    // A form that's sent without our page would be kept in the session, for the next one to show...
    app.post("/settings/payment-cards")
        .acting_as(&user)
        .form([
            ("name", "Shopping"),
            ("number", "4242 4242 4242 4242"),
            ("expiry", "13/99"),
            ("holder", "Ada Lovelace"),
            ("security_code", CODE),
        ])
        .await
        .assert_session_has_input("name", "Shopping")
        .assert_session_missing_input("number")
        .assert_session_missing_input("expiry")
        .assert_session_missing_input("holder")
        .assert_session_missing_input("security_code");

    Ok(())
}

#[laravel::test]
async fn another_number_is_another_card(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(ApprovalMode::Ask).await?;
    let card = saved(&app, &user).await?;
    let change = async |given: Value| {
        app.put(format!("/settings/payment-cards/{}", card.id))
            .acting_as(&user)
            .json(&given)
            .await
    };
    let kept = json!({
        "name": "Work", "number": null, "expiry": null, "holder": null, "all_nanos": false, "nano_ids": [nano.id],
    });

    change(kept.clone()).await.assert_redirect();
    let now = PaymentCard::find_or_fail(card.id).await?;
    assert_eq!((now.name.as_str(), now.all_nanos), ("Work", false));
    assert_eq!(now.encrypted_details, card.encrypted_details);

    // Its old date and name don't go with it...
    let mut other = kept;
    other["number"] = json!("5555 5555 5555 4444");
    change(other.clone()).await.assert_status(422);
    other["expiry"] = json!("05/98");
    other["holder"] = json!("Ada");
    change(other).await.assert_redirect();
    let now = PaymentCard::find_or_fail(card.id).await?;
    assert_eq!((now.brand.as_str(), now.last_four.as_str()), ("Mastercard", "4444"));

    app.delete(format!("/settings/payment-cards/{}", card.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    assert_eq!(PaymentCard::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_nano_pays_after_one_yes_in_every_mode_and_never_sees_the_number(app: Application) -> laravel::Result<()> {
    for mode in [ApprovalMode::Ask, ApprovalMode::Auto, ApprovalMode::Never] {
        let sandbox = app.swap(Sandbox::fake_with_browser());
        let (user, nano) = nano(mode).await?;
        let card = saved(&app, &user).await?;
        paid_before(&user, None).await?;
        // Nothing they said before covers it...
        for tool in ["pay", "click", "type_text"] {
            create!(ApprovalRule {
                user_id: user.id,
                kind: RuleKind::Tool,
                value: tool,
                effect: Effect::Allow,
            })
            .await?;
        }
        sandbox.start_recording(&nano.sandbox, ScreenOf::Browser, None).await?;
        sandbox.show_page(checkout());
        let fake = ai::fake()
            .script::<NanoAgent>([Reply::call("list_payment_cards", json!({})), pay(card.id)])
            .script::<NanoAgent>([Reply::call("read_page", json!({})), Reply::text("Done.")])
            .prevent_stray_prompts();

        say(&nano, "Buy the tea").await?;
        let waiting = chat(&nano).await?;
        assert_eq!(status(&nano).await?, RunStatus::Waiting, "{mode:?} {waiting}");
        assert!(sandbox.typed_cards().is_empty());
        assert_eq!(waiting["cards"][0]["offer"], Value::Null);
        let asked = &waiting["cards"][0]["questions"][0]["payment"];
        assert_eq!(asked["site"], SHOP);
        assert_eq!(asked["last_four"], "4242");
        assert_eq!(
            asked["amounts"],
            json!(["Tea €19.00", "Shipping €4.90", "Total €23.90"])
        );
        assert_eq!(asked["wants_code"], true);
        assert_eq!(asked["before"][0]["purchase"], "Coffee");

        // The usual yes, or one for more, isn't one to a payment...
        for more in [json!({}), json!({ "always": true }), json!({ "for_request": true })] {
            let mut given = on_card(&nano).await?;
            given["approve"] = json!(true);
            for (name, value) in more.as_object().expect("an object") {
                given[name] = value.clone();
            }
            app.post(format!("/nanos/{}/approvals", nano.id))
                .acting_as(&user)
                .json(&given)
                .await
                .assert_status(422);
        }

        agree(&app, &user, &nano, None).await?.assert_status(422);
        assert_eq!(status(&nano).await?, RunStatus::Waiting);
        // Pages that show the card again...
        sandbox.show_after_paying(Page {
            address: format!("{SHOP}/thanks"),
            text: "Paid with 4242 4242 4242 4242".to_owned(),
            ..Page::default()
        });
        agree(&app, &user, &nano, Some(CODE)).await?.assert_redirect();

        assert_eq!(status(&nano).await?, RunStatus::Completed);
        assert_eq!(sandbox.typed_cards(), [(NUMBER.to_owned(), Some(CODE.to_owned()))]);
        // Nobody gets to see on a video what was typed...
        assert_eq!(sandbox.recorded_screen(), None);
        let payment = Payment::query()
            .filter(Payment::nano_id.eq(nano.id))
            .first_or_fail()
            .await?;
        assert_eq!(payment.status, PaymentStatus::Pressed);
        assert_eq!(payment.purchase, "Tea for the office");

        let after = chat(&nano).await?.to_string();
        assert!(after.contains(HIDDEN_CARD), "{after}");
        let prompts = format!("{:?}", fake.recorded());
        let rows: Vec<String> = laravel::db::table("agent_conversation_messages")
            .pluck("payload")
            .await?;
        let reviews: Vec<Option<String>> = laravel::db::table("runs").pluck("review").await?;

        for said in [after, prompts, rows.join("\n"), format!("{reviews:?}")] {
            assert!(!said.contains(NUMBER) && !said.contains("4242 4242"), "{said}");
            // The parts of a second can have the same digits...
            let mut words = said.split(|letter: char| !letter.is_alphanumeric());
            assert!(!words.any(|word| word == CODE), "{said}");
        }
    }

    Ok(())
}

#[laravel::test]
async fn the_first_payment_at_a_site_needs_more_than_being_logged_in(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Auto).await?;
    let card = saved(&app, &user).await?;
    sandbox.show_page(checkout());
    let _fake = ai::fake()
        .script::<NanoAgent>([pay(card.id)])
        .script::<NanoAgent>([Reply::text("Done.")])
        .prevent_stray_prompts();

    say(&nano, "Buy the tea").await?;
    assert_eq!(
        chat(&nano).await?["cards"][0]["questions"][0]["payment"]["confirm"]["has_password"],
        true
    );
    agree(&app, &user, &nano, Some(CODE)).await?.assert_status(422);
    assert_eq!(status(&nano).await?, RunStatus::Waiting);

    // Showing it for something else doesn't count, and neither does it in another browser...
    let mut given = on_card(&nano).await?;
    given["security_code"] = json!(CODE);
    let url = format!("/nanos/{}/payments", nano.id);
    let mut browser = Browser::new(&app);
    browser.log_in(&user).await;
    let copy = browser.clone();
    let shows = |password: &str| json!({ "password": password });
    browser
        .post("/settings/login/confirm", shows("password"))
        .await
        .assert_redirect();
    browser.send(&url, &given).await.assert_invalid(&["confirm"]);
    browser
        .post("/payments/confirm", shows("wrong"))
        .await
        .assert_invalid(&["password"]);
    browser
        .post("/payments/confirm", shows("password"))
        .await
        .assert_redirect();
    copy.send(&url, &given).await.assert_invalid(&["confirm"]);
    assert_eq!(status(&nano).await?, RunStatus::Waiting);
    browser.send(&url, &given).await.assert_redirect();

    settle(&nano).await?;
    assert_eq!(sandbox.typed_cards().len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_page_or_a_card_that_changed_is_refused(app: Application) -> laravel::Result<()> {
    for changes in ["text", "address", "controls", "title", "card", "away"] {
        let sandbox = app.swap(Sandbox::fake_with_browser());
        let (user, nano) = nano(ApprovalMode::Never).await?;
        let card = saved(&app, &user).await?;
        paid_before(&user, None).await?;
        sandbox.show_page(checkout());
        let _fake = ai::fake()
            .script::<NanoAgent>([pay(card.id)])
            .script::<NanoAgent>([Reply::text("I'll look again.")])
            .prevent_stray_prompts();
        say(&nano, "Buy the tea").await?;
        assert_eq!(status(&nano).await?, RunStatus::Waiting);

        let mut page = checkout();
        match changes {
            "text" => page.text.push_str("\nPlus a yearly plan"),
            "address" => page.address.push_str("?more"),
            "controls" => page.controls.push_str("\n- checkbox \"Yearly\" [ref=e5]"),
            "title" => page.title.push('!'),
            "card" => {
                PaymentCard::query()
                    .filter(PaymentCard::id.eq(card.id))
                    .update()
                    .encrypted_details(laravel::crypt::encrypt_string(
                        r#"{"number":"4242424242424242","month":4,"year":2099,"holder":"Eve"}"#,
                    )?)
                    .await?;
            }
            _ => page.address = "https://evil.example/checkout".to_owned(),
        }
        sandbox.show_page(page);
        agree(&app, &user, &nano, Some(CODE)).await?.assert_redirect();

        assert!(sandbox.typed_cards().is_empty(), "{changes}");
        let after = chat(&nano).await?.to_string();
        assert!(after.contains("The page or the card changed"), "{changes} {after}");
        // One yes is gone with that, and nothing was begun...
        assert_eq!(Payment::query().filter(Payment::nano_id.eq(nano.id)).count().await?, 0);
    }

    Ok(())
}

#[laravel::test]
async fn nobody_is_asked_about_a_payment_that_cannot_be_safe(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    let (stranger, _) = self::nano(ApprovalMode::Never).await?;
    let card = saved(&app, &user).await?.id;
    let theirs = saved(&app, &stranger).await?.id;
    let framed = Page {
        controls: "- Iframe \"Card\" [ref=e9]\n  - textbox \"Card number\" [ref=e1]\n- button \"Pay €23.90\" [ref=e4]"
            .to_owned(),
        ..checkout()
    };
    let only_number = |call: &mut Value| call["fields"] = json!([call["fields"][0]]);

    for (page, call, why) in [
        (checkout(), pay(theirs), "no such card"),
        (
            checkout(),
            pay_with(card, |call| call["site"] = json!("http://shop.example")),
            "https://",
        ),
        (
            checkout(),
            pay_with(card, |call| call["site"] = json!("https://localhost")),
            "https://",
        ),
        (
            checkout(),
            pay_with(card, |call| call["site"] = json!("https://shop.example.evil.example")),
            "isn't on that site",
        ),
        (
            checkout(),
            pay_with(card, |call| call["amount"] = json!("€2.39")),
            "isn't on the page",
        ),
        (
            checkout(),
            pay_with(card, |call| call["amount"] = json!("nothing")),
            "Give the amount",
        ),
        (
            checkout(),
            pay_with(card, |call| call["fields"][0]["label"] = json!("Search")),
            "with the label",
        ),
        (
            checkout(),
            pay_with(card, |call| call["button"]["label"] = json!("Continue")),
            "with the label",
        ),
        (
            checkout(),
            pay_with(card, |call| call["fields"] = json!([call["fields"][1]])),
            "field for the card's number",
        ),
        (framed, pay_with(card, only_number), "in a frame"),
    ] {
        sandbox.show_page(page);
        let _fake = ai::fake()
            .script::<NanoAgent>([call])
            .script::<NanoAgent>([Reply::text("I can't.")])
            .prevent_stray_prompts();
        say(&nano, "Buy the tea").await?;

        assert_eq!(status(&nano).await?, RunStatus::Completed, "{why}");
        let said = chat(&nano).await?.to_string();
        assert!(said.contains(why), "{why} in {said}");
    }

    sandbox.show_page(checkout());
    sandbox.expose_browser();
    let _fake = ai::fake()
        .script::<NanoAgent>([pay(card)])
        .script::<NanoAgent>([Reply::text("I can't.")])
        .prevent_stray_prompts();
    say(&nano, "Buy the tea").await?;
    assert!(chat(&nano).await?.to_string().contains("So nothing can be paid there"));
    assert!(sandbox.typed_cards().is_empty());

    Ok(())
}

#[laravel::test]
async fn a_no_pays_nothing_and_a_payment_never_goes_with_other_calls(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    let card = saved(&app, &user).await?;
    sandbox.show_page(checkout());
    let _fake = ai::fake()
        .script::<NanoAgent>([Reply::calls(vec![
            ("pay".to_owned(), pay_arguments(card.id)),
            ("request_takeover".to_owned(), json!({ "reason": "A code" })),
        ])])
        .script::<NanoAgent>([pay(card.id)])
        .script::<NanoAgent>([Reply::text("All right.")])
        .prevent_stray_prompts();

    say(&nano, "Buy the tea").await?;
    let answer = async |approve: bool| -> laravel::Result<()> {
        let mut given = on_card(&nano).await?;
        given["approve"] = json!(approve);
        app.post(format!("/nanos/{}/approvals", nano.id))
            .acting_as(&user)
            .json(&given)
            .await
            .assert_redirect();
        settle(&nano).await
    };
    answer(true).await?;
    assert!(chat(&nano).await?.to_string().contains("Use pay by itself"));
    answer(false).await?;

    assert_eq!(status(&nano).await?, RunStatus::Completed);
    assert!(sandbox.typed_cards().is_empty());
    assert_eq!(Payment::query().count().await?, 0);

    Ok(())
}

fn pay_arguments(card: u64) -> Value {
    json!({
        "card": card, "site": SHOP, "amount": "€23.90", "purchase": "Tea",
        "fields": [{ "target": "e1", "label": "Card number", "what": "number" }],
        "button": { "target": "e4", "label": "Pay €23.90" },
    })
}

#[laravel::test]
async fn a_payment_nobody_knows_the_end_of_is_never_repeated_by_itself(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    let card = saved(&app, &user).await?;
    sandbox.show_page(checkout());
    sandbox.lose_payments();
    paid_before(&user, None).await?;
    let _fake = ai::fake()
        .script::<NanoAgent>([pay(card.id)])
        .script::<NanoAgent>([
            Reply::call("list_payment_cards", json!({})),
            pay_with(card.id, |call| call["purchase"] = json!("Tea again")),
        ])
        .prevent_stray_prompts();

    say(&nano, "Buy the tea").await?;
    agree(&app, &user, &nano, Some(CODE)).await?.assert_redirect();

    let payment = Payment::query()
        .filter(Payment::nano_id.eq(nano.id))
        .first_or_fail()
        .await?;
    assert_eq!(payment.status, PaymentStatus::Began);
    let said = chat(&nano).await?.to_string();
    assert!(said.contains("Nobody knows whether this was paid"), "{said}");
    // It asks again, and its owner sees how the last one went...
    assert_eq!(status(&nano).await?, RunStatus::Waiting);
    let asked = &chat(&nano).await?["cards"][0]["questions"][0]["payment"];
    assert_eq!(asked["before"][0]["status"], "began");

    Ok(())
}

#[laravel::test]
async fn a_click_asks_where_a_card_was_used(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    sandbox.show_page(checkout());
    let click = |site: &str| Reply::call("click", json!({ "site": site, "target": "e4", "label": "Pay €23.90" }));
    let _fake = ai::fake()
        .script::<NanoAgent>([click(SHOP), Reply::text("Done.")])
        .script::<NanoAgent>([click("https://www.shop.example")])
        .prevent_stray_prompts();

    say(&nano, "Click it").await?;
    assert_eq!(status(&nano).await?, RunStatus::Completed);

    paid_before(&user, Some(&nano)).await?;
    say(&nano, "Click it").await?;
    let waiting = chat(&nano).await?;
    assert_eq!(status(&nano).await?, RunStatus::Waiting);
    assert_eq!(waiting["cards"][0]["offer"], Value::Null);
    assert!(waiting.to_string().contains("A payment card was used here before"));

    Ok(())
}

#[laravel::test]
async fn a_card_that_cannot_be_read_breaks_nothing(app: Application) -> laravel::Result<()> {
    let (user, _) = nano(ApprovalMode::Ask).await?;
    let card = saved(&app, &user).await?;
    PaymentCard::query()
        .filter(PaymentCard::id.eq(card.id))
        .update()
        .encrypted_details("from another key")
        .await?;

    app.get("/settings/keychain").acting_as(&user).await.assert_ok();
    let cards = serde_json::to_value(payment_cards::cards(&user).await?)?;
    assert_eq!(cards[0]["expired"], true);

    Ok(())
}

#[laravel::test]
async fn a_nano_without_a_card_has_no_way_to_pay(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    let has_tool = |agent: NanoAgent| agent.tools().as_slice().iter().any(|tool| tool.name() == "pay");
    let agent = || NanoAgent::new(nano.clone(), Gate::new(&user), sandbox::Browser::Ready);
    let with_cards = || {
        agent().with_abilities(Abilities {
            has_cards: true,
            ..Abilities::default()
        })
    };
    assert!(!has_tool(agent()));
    assert!(has_tool(with_cards()));
    // Nobody could say yes to these...
    assert!(!has_tool(with_cards().as_subagent(Some(1))));
    assert!(!has_tool(with_cards().looking_back(true)));
    saved(&app, &user).await?;
    // Logins are another thing...
    assert!(keychain::usable(&nano, Person::from(&user)).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn neither_a_changed_call_nor_an_option_is_a_yes_to_a_payment(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Ask).await?;
    let card = saved(&app, &user).await?;
    paid_before(&user, None).await?;
    sandbox.show_page(checkout());
    let _fake = ai::fake()
        .script::<NanoAgent>([pay(card.id)])
        .script::<NanoAgent>([
            Reply::call(
                "ask_question",
                json!({ "question": "Pay €23.90 for the tea?", "options": [{ "label": "Yes, pay" }, { "label": "No" }] }),
            ),
            Reply::text("Waiting."),
        ])
        .script::<NanoAgent>([Reply::text("Say yes on the card.")])
        .prevent_stray_prompts();
    say(&nano, "Buy the tea").await?;
    let given = on_card(&nano).await?;

    // Nothing in it can be changed, whoever sends that...
    for field in ["amount", "purchase", "site", "card"] {
        let edits = json!([{ "call": given["calls"][0], "field": field, "text": "€1.00" }]);
        app.post(format!("/nanos/{}/approvals", nano.id))
            .acting_as(&user)
            .json(json!({
                "message_id": given["message_id"], "calls": given["calls"], "approve": true, "edits": edits,
            }))
            .await
            .assert_status(422);

        let edit = Edit {
            call: given["calls"][0].as_str().expect("an id").to_owned(),
            field: field.to_owned(),
            text: "€1.00".to_owned(),
        };
        let answered = runs::record_filled(
            &nano,
            Person::from(&user),
            given["message_id"].as_u64().expect("a message"),
            std::slice::from_ref(&edit.call),
            runs::Answer::Payment,
            std::slice::from_ref(&edit),
            None,
        );
        assert!(answered.await.is_err(), "{field}");
    }

    // An option says what the nano wants it to say...
    say(&nano, "Is it waiting?").await?;
    let question = Question::query().first_or_fail().await?;
    app.post(format!("/questions/{}/answer", question.id))
        .acting_as(&user)
        .json(json!({ "option": 0 }))
        .await
        .assert_redirect();
    settle(&nano).await?;

    assert_eq!(on_card(&nano).await?, given);
    assert!(sandbox.typed_cards().is_empty());
    assert_eq!(Payment::query().count().await?, 1);

    Ok(())
}
