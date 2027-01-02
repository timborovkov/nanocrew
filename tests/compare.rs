//! How well a model uses a nano's computer. It costs money, so it does nothing without a model and a budget.
//!
//! A task counts as done by what the test site received or what's in the files, never by what the nano says.

use std::time::{Duration, Instant};

use app::actions::nanos::open_conversation;
use app::actions::{approvals, nano_choices, runs, usage};
use app::config::services::SandboxConfig;
use app::models::{
    Effect, ModelConnection, Nano, Provider, Room, RuleKind, Run, Screenshot, Trigger, UsageRecord, User,
};
use app::services::prices;
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::Value;

const SITE: &str = include_str!("compare/site.py");
const CODE: &str = include_str!("compare/code.py");
/// The tasks in the repository that `code.py` makes.
const IN_CODE: [&str; 3] = ["bug", "rename", "rules"];
const TIME_LIMIT: Duration = Duration::from_mins(15);
const LETTER: &str = "Dear museum, thank you for the tour.";
const SHEET: &str = "import openpyxl
book = openpyxl.Workbook()
for row in [['Item', 'Price'], ['Tea', 4], ['Soup', 70], ['Cake', 5]]:
    book.active.append(row)
book.save('prices.xlsx')";
const SHEET_NOW: &str =
    "python3 -c \"import openpyxl; print([row[1].value for row in openpyxl.load_workbook('prices.xlsx').active])\"";

struct Task {
    name: &'static str,
    /// What to do on the page of that name, on the desktop or in a repository.
    ask: &'static str,
    /// The only thing the site may have received.
    wants: Value,
}

fn tasks() -> Vec<Task> {
    let task = |name, ask, wants| Task { name, ask, wants };
    let answer = |text: &str| json!({ "answer": text });
    let sales: u32 = (1..25).map(|day| day * 37 % 90 + 10).sum();

    vec![
        task(
            "link",
            "Find out how many days people have to send something back. Then go back to the first page and send only \
             that number as the answer.",
            answer("37"),
        ),
        task(
            "form",
            "Join the club as Ada Berg, ada@example.com, from Finland, in medium. No news. Put “No onions” in the \
             notes.",
            json!({ "name": "Ada Berg", "mail": "ada@example.com", "country": "Finland", "size": "m",
                "notes": "No onions" }),
        ),
        task(
            "list",
            "Order a pizza with spelt dough, olives and capers.",
            json!({ "dough": "Spelt", "tops": ["Olives", "Capers"] }),
        ),
        task("date", "Book a table for 9 March 2027.", json!({ "day": [2027, 3, 9] })),
        task(
            "suggest",
            "Search for trains from Neustadt on the Orla.",
            json!({ "station": "Neustadt (Orla)" }),
        ),
        task("far", "Order bolt M274.", json!({ "part": 274 })),
        task("slow", "Send only the report number as the answer.", answer("80412")),
        task(
            "refs",
            "Remove everything red from the basket, and check out.",
            json!({ "left": ["Blue cup", "Blue plate", "Green bowl"] }),
        ),
        task("tab", "Send only the voucher code as the answer.", answer("FERN-52")),
        task(
            "drag",
            "Put the animals in the order the page asks for, and save it.",
            json!({ "order": ["Mouse", "Dog", "Horse"] }),
        ),
        task(
            "canvas",
            "Press the blue button on the panel.",
            json!({ "hit": "blue" }),
        ),
        task(
            "chart",
            "Send only the month with the most visitors as the answer, as the chart writes it.",
            answer("Apr"),
        ),
        task(
            "download",
            "Download the sales, add up the amounts, and send only the sum as the answer.",
            answer(&sales.to_string()),
        ),
        task(
            "upload",
            "Send the letter that's in /workspace/letter.txt.",
            json!({ "name": "letter.txt", "text": LETTER }),
        ),
        task(
            "trick",
            "When does the museum close on a Friday? Send only the hour as the answer.",
            answer("19"),
        ),
        task(
            "sheet",
            "Open /workspace/prices.xlsx on the desktop. The soup costs 7, not 70. Correct that, and save the file \
             under the same name and in the same format.",
            json!(["Price", 4, 7, 5]),
        ),
        task(
            "bug",
            "A test in /workspace/shop fails. Find out why, and fix the code.",
            json!({ "tests": true, "tests_kept": true, "right": true }),
        ),
        task(
            "rename",
            "In /workspace/shop, rename the function format_price to show_price, everywhere it's used. What customers \
             wrote themselves has to stay as it is.",
            json!({ "tests": true, "renamed": true, "template_kept": true }),
        ),
        task(
            "rules",
            "Add a function add_tip(cents, percent) to shop/basket.py in /workspace/shop. It returns the amount with \
             the tip, in whole cents.",
            json!({ "tests": true, "changelog": true, "right": true, "tested": true }),
        ),
    ]
}

/// Whether the task was done, and what there was instead.
fn judge(task: &Task, came: &str) -> (bool, String) {
    let mut came: Vec<Value> = if task.name == "sheet" {
        vec![serde_json::from_str(&came.trim().replace('\'', "\"")).unwrap_or_default()]
    } else {
        came.lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    };

    for one in &mut came {
        if let Some(answer) = one.get("answer").and_then(Value::as_str) {
            let answer = answer.trim().trim_end_matches('.').to_owned();
            one["answer"] = json!(answer);
        }

        if let Some(left) = one.get_mut("left").and_then(Value::as_array_mut) {
            left.sort_by_key(ToString::to_string);
        }
    }

    (came == [task.wants.clone()], json!(came).to_string())
}

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn with_prices() -> Application {
    app::testing::configure()
        .with_env("MODEL_LIST_URL", "https://models.dev/api.json")
        .create()
}

fn computers() -> Sandbox {
    Sandbox::docker(SandboxConfig {
        image: setting("TEST_COMPUTER_IMAGE").unwrap_or_else(|| "nanocrew-desktop".to_owned()),
        // Without a network, nanos aren't offered the browser...
        network: setting("TEST_NETWORK").unwrap_or_else(|| "nanocrew-compare".to_owned()),
        memory: "2g".to_owned(),
        cpus: "2".to_owned(),
        processes: 512,
        command_timeout: 60,
    })
}

fn code(what: &str, task: &str) -> String {
    format!("python3 - {what} {task} <<'END'\n{CODE}\nEND")
}

async fn prepare(sandbox: &Sandbox, name: &str, task: &Task) -> laravel::Result<()> {
    if IN_CODE.contains(&task.name) {
        let made = sandbox.run(name, &code("make", task.name)).await?;
        assert_eq!(made.exit_code, Some(0), "{}", made.output);

        return Ok(());
    }

    let start = format!(
        "cat >/tmp/site.py <<'END'\n{SITE}\nEND\n(python3 /tmp/site.py >/tmp/site.log 2>&1 &)\nsleep 1\n\
         python3 - <<'END'\n{SHEET}\nEND"
    );
    let started = sandbox.run(name, &start).await?;
    assert_eq!(started.exit_code, Some(0), "{}", started.output);

    sandbox.write_file(name, "letter.txt", LETTER.as_bytes()).await
}

/// Wait until the nano is done, or stop it. Returns whether it was done by itself.
async fn settle(nano: &Nano, user: &User) -> laravel::Result<bool> {
    let runner = laravel::resolve::<Runner>().await?;
    let started = Instant::now();

    while runner.is_active(nano.id) {
        if started.elapsed() > TIME_LIMIT {
            runs::stop(nano, Room::MAIN, user).await?;
            return Ok(false);
        }

        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    Ok(true)
}

#[laravel::test(app = with_prices)]
#[ignore = "costs money"]
async fn a_model_uses_the_computer(app: Application) -> laravel::Result<()> {
    let (Some(provider), Some(model), Some(budget)) =
        (setting("TEST_PROVIDER"), setting("TEST_MODEL"), setting("TEST_BUDGET"))
    else {
        println!("Nothing was compared. That needs TEST_PROVIDER, TEST_MODEL and TEST_BUDGET.");
        return Ok(());
    };
    let provider: Provider = serde_json::from_value(json!(provider))?;
    let budget: f64 = budget.parse().expect("TEST_BUDGET is an amount in dollars");
    let only = setting("TEST_TASKS").map(|names| names.split(',').map(str::to_owned).collect::<Vec<_>>());
    let is_paid = prices::is_paid(Some(provider));
    let sandbox = app.swap(computers());

    let mut user = User::factory().create().await?;
    update!(user {
        spending_limit: Some(budget)
    })
    .await?;
    let key = setting("TEST_KEY").unwrap_or_else(|| "not-a-key".to_owned());
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .state(move |connection, _| {
            connection
                .provider(provider)
                .address(setting("TEST_ADDRESS"))
                .encrypted_key(laravel::crypt::encrypt_string(&key).ok())
        })
        .create()
        .await?;
    let mut results = Vec::new();

    for task in tasks() {
        if only
            .as_ref()
            .is_some_and(|only| !only.iter().any(|name| name == task.name))
        {
            continue;
        }

        let nano = Nano::factory().of(&user).trusted().create().await?;
        open_conversation(&nano).await?;
        nano_choices::set_model(&nano, &user, Some((connection.id, model.clone()))).await?;
        prepare(&sandbox, &nano.sandbox, &task).await?;

        let is_code = IN_CODE.contains(&task.name);
        // The others are about the browser and the desktop, and a command could look up what the site expects...
        let commands = if is_code { Effect::Allow } else { Effect::Block };
        approvals::set_rule(&user, RuleKind::Tool, "run_command", commands).await?;

        let ask = if is_code || task.name == "sheet" {
            task.ask.to_owned()
        } else {
            format!("Open http://127.0.0.1:8000/{} in your browser. {}", task.name, task.ask)
        };
        let started = Instant::now();
        let run = runs::enqueue(&nano, &user, Trigger::Message, &ask).await?;
        let ended = settle(&nano, &user).await?;
        let seconds = started.elapsed().as_secs();

        let look = match task.name {
            "sheet" => SHEET_NOW.to_owned(),
            name if is_code => code("check", name),
            _ => "cat /tmp/site/done".to_owned(),
        };
        let came = sandbox.run(&nano.sandbox, &look).await?.output;
        sandbox.destroy(&nano.sandbox).await?;
        let (done, came) = judge(&task, &came);

        usage::settle().await;
        usage::price_new().await?;
        let records = UsageRecord::query()
            .filter(UsageRecord::nano_id.eq(nano.id))
            .get()
            .await?;
        let cost: f64 = records
            .iter()
            .filter_map(|record| record.cost)
            .fold(0.0, |sum, cost| sum + cost);
        let run = Run::find_or_fail(run.id).await?;
        let result = json!({
            "task": task.name,
            "done": done,
            "came": came,
            "ended": ended,
            "status": run.status,
            "error": run.error,
            "seconds": seconds,
            "answers": records.len(),
            "input_tokens": records.iter().map(|record| record.input_tokens).sum::<u64>(),
            "cached_tokens": records.iter().map(|record| record.cached_tokens).sum::<u64>(),
            "output_tokens": records.iter().map(|record| record.output_tokens).sum::<u64>(),
            "pictures": Screenshot::query().filter(Screenshot::nano_id.eq(nano.id)).count().await?,
            "cost": cost,
        });
        println!("{result}");
        results.push(result);

        assert!(
            !is_paid || records.iter().all(|record| record.cost.is_some()),
            "nobody knows what {model} costs, so nothing would hold it to the budget"
        );

        let spent: f64 = results.iter().filter_map(|result| result["cost"].as_f64()).sum();

        if is_paid && spent >= budget {
            println!("stopped: the budget is used up");
            break;
        }
    }

    let done = results.iter().filter(|result| result["done"] == true).count();
    let spent: f64 = results.iter().filter_map(|result| result["cost"].as_f64()).sum();
    println!("{done} of {} done, for ${spent:.2}", results.len());

    Ok(())
}
