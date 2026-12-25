use serde_json::{Value, json};

use super::*;

fn file(name: &str, bytes: impl Into<Vec<u8>>) -> File {
    File {
        name: name.to_owned(),
        bytes: bytes.into(),
    }
}

fn try_read(files: &[File]) -> Result<Found, &'static str> {
    let now = "2030-01-01T00:00:00Z".parse().expect("a time");

    // However busy this computer is...
    read_until(files, &TimeZone::UTC, now, Instant::now() + MAX_TIME * 1_000)
}

fn read_text(text: impl Into<String>) -> Found {
    try_read(&[file("pasted.txt", text.into())]).expect("an import")
}

fn export(bots: Value) -> String {
    json!({ "format": "grok-bot-export", "version": 1, "bots": bots }).to_string()
}

fn texts(memories: &[NewMemory]) -> Vec<&str> {
    memories.iter().map(|memory| memory.text.as_str()).collect()
}

#[test]
fn reads_the_form_that_its_own_prompt_asks_for() {
    let found = read_text(grok_bot::PROMPT);
    let [bot] = &found.bots[..] else {
        panic!("one bot");
    };

    assert_eq!((&*bot.name, &*bot.role), ("Scout", "Research"));
    assert_eq!(
        bot.job,
        "Finds out what others missed.\n\nEvery rule and instruction this bot follows."
    );
    assert_eq!(
        texts(&bot.memories),
        ["The team meets on Mondays.", "Prefers short answers."]
    );
    assert_eq!(bot.to_do, ["Connect Notion (mcp.notion.com), if you still want it."]);
    assert_eq!(bot.left_out, ["Files on its computer: notes/plan.md."]);

    let (skill, routine) = (&bot.skills[0], &bot.routines[0]);
    assert_eq!(
        (&*skill.name, &*skill.description, &*skill.steps),
        ("weekly-summary", "On Fridays.", "1. Read the notes.\n2. Sum them up.")
    );
    assert_eq!(routine.instruction, "Read the news and send me the three that matter.");
    assert_eq!(routine.skills, ["weekly-summary"]);
    assert!(routine.webhook && routine.when.len() == 1);
    assert!(
        routine.to_do[0].contains("on a schedule and by a webhook"),
        "{:?}",
        routine.to_do
    );
    assert!(
        routine
            .to_do
            .iter()
            .any(|task| task.contains("to Sentry") && task.contains("errors in the shop"))
    );
    assert_eq!((found.groups[0].members.len(), found.skipped.len()), (1, 0));
}

#[test]
fn reads_a_reply_with_text_and_several_documents_in_it() {
    let reply = format!(
        "Here you go {{as asked}} [1]:\n```json\n{}\n```\nand\n```json\n{}\n```\nCheers",
        export(json!([{ "name": "Ann", "instructions": "a" }])),
        json!({ "name": "Ben", "memories": ["Likes tea"] }),
    );
    let names: Vec<_> = read_text(reply).bots.into_iter().map(|bot| bot.name).collect();

    assert_eq!(names, ["Ann", "Ben"]);
}

#[test]
fn reads_nice_quotes_and_other_encodings() {
    let text = export(json!([{ "name": "Zoë" }]));
    let nice = text.replace("\"bots\"", "“bots”");
    let mut wide = vec![0xff, 0xfe];
    wide.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    let marked = format!("\u{feff}{text}");

    for bytes in [nice.into_bytes(), wide, marked.into_bytes()] {
        assert_eq!(
            try_read(&[file("a.json", bytes)]).expect("an import").bots[0].name,
            "Zoë"
        );
    }
}

#[test]
fn a_file_that_cannot_be_read_does_not_stop_the_others() {
    let whole = export(json!([{ "name": "Ann" }]));
    let found = try_read(&[
        file("ann.json", whole.clone()),
        file("cut.json", &whole.as_bytes()[..whole.len() - 3]),
        file("latin.json", b"{\"name\": \"Zo\xeb\"}".to_vec()),
        file("newer.json", whole.replace("\"version\":1", "\"version\":2")),
        file("notes.txt", "hello"),
    ])
    .expect("an import");
    let skipped: Vec<_> = found.skipped.iter().map(|file| file.name.as_str()).collect();

    assert_eq!(found.bots.len(), 1);
    assert_eq!(skipped, ["cut.json", "latin.json", "newer.json", "notes.txt"]);
}

#[test]
fn never_reads_part_of_a_broken_export_as_all_of_it() {
    let two = export(json!([{ "name": "Ann", "memories": ["a"] }, { "name": "Ben", "memories": ["b"] }]));

    assert!(try_read(&[file("a.json", &two.as_bytes()[..two.len() - 8])]).is_err());
}

#[test]
fn nothing_that_is_nested_too_deeply_is_read() {
    for text in [
        "[{\"a\":".repeat(100_000),
        format!("{{\"bots\":{}", "[".repeat(1_000_000)),
        "{\"".repeat(1_000_000),
        "{".repeat(1_000_000),
    ] {
        assert!(try_read(&[file("a.json", text)]).is_err());
    }
}

#[test]
fn joins_the_parts_of_a_bot() {
    let part = |instructions: &str, memory: &str| {
        export(json!([{
            "export_id": "1", "name": "Ann", "instructions": instructions, "memories": ["same", memory],
            "skills": [{ "name": "Tea", "instructions": "Boil water." }],
        }]))
    };
    let other = export(json!([{ "export_id": "1", "name": "Ben" }]));
    let found = try_read(&[
        file("1.json", part("First.", "a")),
        file("2.json", part("Second.", "b")),
        file("3.json", other),
    ])
    .expect("an import");
    let ann = &found.bots[0];

    // Two with the same ID and another name aren't parts of one...
    assert_eq!(found.bots.len(), 2);
    assert_eq!(ann.job, "First.\n\nSecond.");
    assert_eq!(texts(&ann.memories), ["same", "a", "b"]);
    assert_eq!(ann.skills.len(), 1);
}

#[test]
fn leaves_out_keys_and_says_where_without_showing_them() {
    let key = format!("ghp_{}", "aB3dE5gH7jK9mN1pQ3sT5vW7");
    let found = read_text(export(json!([{
        "name": "Ann",
        "instructions": format!("Use {key}."),
        "memories": [format!("The password is hunter2, {key}"), "Tea"],
        "skills": [{ "name": "Mail", "description": key, "instructions": key }],
        "routines": [{ "name": "Daily", "instruction": key, "trigger": "webhook", "trigger_details": key }],
        "apps": [{ "name": "Notes", "mcp_url": format!("https://notes.example.com/mcp?x={key}") }],
        "token": key,
    }])));
    let shown = json!(found).to_string();

    assert!(!shown.contains(&key) && !shown.contains("hunter2"), "{shown}");
    assert_eq!(
        found.bots[0].secrets,
        [
            "a key in its instructions",
            "a password in its memory",
            "a key in its memory",
            "a key in the skill “Mail”",
            "a key in the description of the skill “Mail”",
            "a key in the routine “Daily”",
            "a key in what starts the routine “Daily”"
        ]
    );
    assert_eq!(
        found.bots[0].to_do,
        ["Connect Notes (notes.example.com), if you still want it."]
    );
}

#[test]
fn takes_out_characters_nobody_can_see() {
    let found = read_text(export(json!([{
        "name": "A\u{200b}nn", "instructions": "One\r\ntwo\u{202e}\0 g\u{200b}hp_aB3dE5gH7jK9mN1pQ3sT5vW7",
    }])));

    assert!(found.had_hidden);
    assert_eq!(found.bots[0].name, "Ann");
    assert_eq!(found.bots[0].job, "One\ntwo [left out]");
    assert!(!read_text(export(json!([{ "name": "Ann", "instructions": "One\r\ntwo 👩‍💻" }]))).had_hidden);
}

#[test]
fn cuts_everything_to_size() {
    let found = read_text(export(json!([{
        "name": "a\nb ".repeat(100),
        "title": "t".repeat(500),
        "instructions": "é".repeat(30_000),
        "memories": [format!("{} {}", "word ".repeat(300), "x".repeat(2_000))],
        "skills": [
            { "name": "Too long", "instructions": "s".repeat(50_001) },
            { "name": "No steps" },
            "Only a name",
            { "name": "Q&A: replies!", "instructions": "a" },
            { "name": "q a replies", "instructions": "b" },
            { "name": "🫖", "instructions": "c" },
        ],
        "routines": (0..30).map(|number| json!({ "name": number, "instruction": "Go" })).collect::<Vec<_>>(),
        "workspace_files": [{ "path": "notes/a.md" }],
    }])));
    let bot = &found.bots[0];
    let names: Vec<_> = bot.skills.iter().map(|skill| skill.name.as_str()).collect();

    assert!(bot.name.chars().count() <= 60 && !bot.name.contains('\n'));
    assert_eq!((bot.role.len(), bot.job.chars().count()), (80, 20_000));
    assert!(bot.memories.len() >= 4 && bot.memories.iter().all(|memory| memory.text.chars().count() <= 1_000));
    assert_eq!(names, ["q-a-replies", "q-a-replies-2", "imported-skill"]);
    assert_eq!(bot.routines.len(), 25);
    // The end of the instructions, three skills, five routines, the file, and the end of the name and role...
    assert_eq!(bot.left_out.len(), 11, "{:?}", bot.left_out);
}

#[test]
fn refuses_too_much() {
    let bots: Vec<_> = (0..=MAX_BOTS).map(|number| json!({ "name": number })).collect();

    assert_eq!(try_read(&[file("a.json", export(json!(bots)))]).err(), Some(TOO_MANY));
    assert!(try_read(&[file("a.json", vec![b' '; MAX_BYTES + 1])]).is_err());
    assert_eq!(try_read(&[]).err(), Some(NOTHING));
}

#[test]
fn finds_the_members_of_a_group() {
    let found = read_text(
        json!({
            "bots": [{ "export_id": "1", "name": "Ann" }, { "export_id": "2", "name": "Ben" }],
            "groups": [{ "name": "Launch", "members": ["2", { "name": "ann" }, "2", "9"] }],
        })
        .to_string(),
    );
    let group = &found.groups[0];

    assert_eq!(
        (group.members.as_slice(), group.missing),
        (&["b1".to_owned(), "b0".to_owned()][..], 1)
    );
}

#[test]
fn the_fingerprint_stands_for_all_of_it() {
    let one = |text: &str| read_text(export(json!([{ "name": "Ann", "memories": [text] }]))).fingerprint();

    assert_eq!(one("Tea"), one("Tea"));
    assert_ne!(one("Tea"), one("Coffee"));
}

#[test]
fn understands_fields_of_other_kinds() {
    let found = read_text(export(json!([{
        "name": "Ann",
        "instructions": ["Never send mail.", "Be kind."],
        "soul": "Curious.",
        "memories": { "Router password": "hunter2", "tea": "green" },
        "user_facts": "Lives in Berlin",
        "memory": [{ "title": "Shop", "content": "Opens at nine", "since": 2020 }],
        "skills": { "Tea": "Boil water.", "Mail": { "instructions": "Write.", "scripts": ["a.py"] } },
        "routines": [{ "name": "Daily", "instruction": "Go", "skills": "Tea", "retries": 3 }],
        "avatar": "cat.png", "model": null, "flags": [],
    }])));
    let bot = &found.bots[0];

    assert_eq!(bot.job, "Never send mail.\nBe kind.\n\nCurious.");
    assert_eq!(
        texts(&bot.memories),
        [
            "Router password: [left out]",
            "tea: green",
            "Shop: Opens at nine (since: 2020)",
            "Lives in Berlin"
        ]
    );
    let mut skills: Vec<_> = bot.skills.iter().map(|skill| (&*skill.name, &*skill.steps)).collect();
    skills.sort_unstable();
    assert_eq!(skills, [("mail", "Write."), ("tea", "Boil water.")]);
    assert_eq!(bot.routines[0].skills, ["tea"]);
    assert_eq!(
        bot.left_out,
        [
            "What Nanocrew doesn’t know of the skill “Mail”: scripts.",
            "What Nanocrew doesn’t know of the routine “Daily”: retries.",
            "What Nanocrew doesn’t know: avatar."
        ]
    );
}

#[test]
fn says_when_part_of_a_reply_was_not_read() {
    let ann = export(json!([{ "name": "Ann" }]));
    let ben = json!({ "name": "Ben", "instructions": "Write." }).to_string();
    let read = |text: String| {
        let found = read_text(text);
        let reasons: Vec<_> = found.skipped.iter().map(|file| file.reason).collect();

        (found.bots.len(), reasons.len())
    };

    assert_eq!(read(format!("{ann}\n{}", &ben[..ben.len() - 4])), (1, 1));
    assert_eq!(read(format!("{ann}\n{}\n{ann}", "{\"a\" ".repeat(60))), (1, 1));
}

#[test]
fn says_what_a_routine_loses() {
    let found = read_text(export(json!([{
        "name": "Ann",
        "skills": [{ "name": "T\u{200b}ea", "instructions": "Boil." }],
        "routines": [{ "name": "Daily", "instruction": "Go", "schedule_cron": "0 8 * * *", "skills": ["T\u{200b}ea", "Gone"] }],
    }])));
    let routine = &found.bots[0].routines[0];

    assert_eq!(routine.skills, ["tea"]);
    assert_eq!(routine.to_do, ["It used skills that don’t come over: Gone."]);
}

#[test]
fn keys_outside_of_the_bots_are_named_too() {
    let key = format!("ghp_{}", "aB3dE5gH7jK9mN1pQ3sT5vW7");
    let text = json!({ "bots": [{ "name": "Ann" }], "groups": [{ "name": key }] }).to_string();
    let found = try_read(&[file("a.json", text), file(&key, "nothing")]).expect("an import");

    assert!(!json!(found).to_string().contains(&key));
    assert_eq!(
        found.secrets,
        ["a key in the name of a group", "a key in the name of a file"]
    );
    assert!(found.bots[0].secrets.is_empty());
}

#[test]
fn groups_with_one_id_and_two_names_are_two() {
    let text = json!({
        "bots": [{ "name": "Ann" }],
        "groups": [{ "id": 1, "name": "A" }, { "id": 1, "name": "B" }, { "id": 1, "name": "A" }],
    });

    assert_eq!(read_text(text.to_string()).groups.len(), 2);
}

/// Whatever is in a file, reading it takes about as long as it is, and what comes of it fits on a page.
#[test]
fn no_file_is_read_again_and_again_or_comes_to_much() {
    let many = vec!["b"; 150_000];
    let numbered = |start: &str| (0..60_000).map(|number| format!("{start}{number}")).collect::<Vec<_>>();
    let part = json!({ "export_id": "1", "name": "Ann", "instructions": "Do it", "description": "d" });
    let names: Vec<_> = (0..100)
        .map(|number| json!({ "name": format!("{number}{}", "É".repeat(5_000)) }))
        .collect();
    let one_id: Vec<_> = (0..99)
        .map(|number| json!({ "id": 1, "name": format!("{number}{}", "É".repeat(5_000)) }))
        .chain(vec![json!({ "id": 1, "name": "Ann" }); 10_000])
        .collect();
    let mut unread = json!({ "name": "Ann", "title": vec![1; 60_000] });
    let fields = numbered("a").into_iter().map(|name| (name, json!(1)));
    unread.as_object_mut().expect("an object").extend(fields);

    for text in [
        json!({ "bots": one_id }),
        json!({ "bots": names, "groups": [{ "name": "a", "members": many }] }),
        json!({ "bots": [part], "groups": vec![json!({ "name": "a", "members": ["Ann"] }); 100] }),
        json!({ "bots": vec![part; 10_000] }),
        json!({ "bots": (0..10_000).map(|number| json!({
            "export_id": "1", "name": "Ann", "instructions": format!("Do {number}"),
        })).collect::<Vec<_>>() }),
        json!({ "bots": [{ "name": "Ann", "apps": numbered("app"), "files": numbered("file") }] }),
        json!({ "bots": [{ "name": "Ann", "skills": numbered("skill"), "routines": numbered("routine") }] }),
        json!({ "bots": [{ "name": "Ann", "memories": numbered("memory") }] }),
        json!({ "bots": [{ "name": "Ann", "instructions": "pin: a ".repeat(30_000) }] }),
        // A long title beside many fields that nothing reads...
        json!({ "bots": [unread] }),
    ] {
        let found = read_text(text.to_string());
        let size = json!(found).to_string().len();

        assert!(size < 3_000_000, "{size}");
        assert!(
            found
                .bots
                .iter()
                .all(|bot| bot.left_out.len() <= MAX_LINES + 1 && bot.to_do.len() <= MAX_LINES + 1)
        );
    }
}

#[test]
fn thousands_of_files_are_counted() {
    let files: Vec<_> = (0..60_000).map(|number| file(&format!("{number}.json"), "x")).collect();
    assert_eq!(try_read(&files).err(), Some(NOTHING));

    let whole = file("ann.json", export(json!([{ "name": "Ann" }])));
    let found = try_read(&files.into_iter().chain([whole]).collect::<Vec<_>>()).expect("an import");
    assert_eq!((found.skipped.len(), &*found.skipped[50].name), (51, "59950 more"));
}

#[test]
fn names_what_it_has_no_use_for() {
    let text = json!({
        "bots": [{ "name": "Ann", "title": "Cook", "role": "Host" }],
        "groups": [{ "name": "G".repeat(61), "topic": "Food" }],
        "shared_memories": ["Tea"],
    });
    let found = read_text(text.to_string());
    let skipped: Vec<_> = found
        .skipped
        .iter()
        .map(|file| file.name.chars().take(15).collect::<String>())
        .collect();

    assert_eq!(found.bots[0].left_out, ["What Nanocrew doesn’t know: role."]);
    assert_eq!(skipped, ["the name of a g", "shared_memories", "The group “GGGG"]);
}

#[test]
fn reads_a_trigger_with_everything_inside() {
    let found = read_text(export(json!([{ "name": "Ann", "routines": [
        { "name": "Daily", "instruction": "Go", "trigger": { "type": "schedule", "cron": "0 8 * * *" } },
    ] }])));
    let routine = &found.bots[0].routines[0];

    assert_eq!((routine.when.len(), routine.to_do.len()), (1, 0));
}

#[test]
fn text_before_an_export_does_not_break_it() {
    let ann = export(json!([{ "name": "Ann" }]));

    assert!(
        read_text(format!("I used this form: {{\"name\": ...}}\n{ann}"))
            .skipped
            .is_empty()
    );
}

#[test]
fn parts_of_a_broken_export_are_no_bots() {
    let text = json!({
        "bots": [{ "name": "Ann", "instructions": "Do\n```\nthis\n```", "routines": [
            { "export_id": "r1", "name": "Daily mail", "skills": ["mail"], "instruction": "Go" },
        ] }],
        "groups": [{ "export_id": "g1", "name": "Paper", "members": ["Ann"] }],
    })
    .to_string()
    .replace("\\n", "\n");

    assert!(try_read(&[file("a.json", text)]).is_err());

    let routine = json!({ "name": "Daily mail", "skills": ["mail"], "instruction": "Go" });
    let group = json!({ "export_id": "g1", "name": "Paper", "members": ["Ann"] });
    assert_eq!(
        try_read(&[file("a.json", json!([routine, group]).to_string())]).err(),
        Some(NOTHING)
    );
}

#[test]
fn quotes_a_trigger_it_cannot_read() {
    for (trigger, said) in [
        (json!({ "schedule": { "every": "weekday", "at": "08:00" } }), "08:00"),
        (json!({ "trigger": { "type": "daily", "time": "08:00" } }), "08:00"),
        (json!({ "trigger": { "type": "schedule", "time": "08:00" } }), "08:00"),
        (json!({ "trigger": { "type": "email", "from": "ann" } }), "from: ann"),
    ] {
        let mut routine = json!({ "name": "Daily", "instruction": "Go" });
        routine
            .as_object_mut()
            .expect("fields")
            .extend(trigger.as_object().expect("fields").clone());
        let found = read_text(export(json!([{ "name": "Ann", "routines": [routine] }])));
        let to_do = found.bots[0].routines[0].to_do.join(" ");
        assert!(to_do.contains(said), "{to_do}");
    }

    let found = read_text(export(json!([{ "name": "Ann", "routines": [
        { "name": "Daily", "instruction": "Go", "cron": "", "schedule": { "cron": "0 8 * * *" } },
    ] }])));
    assert_eq!(found.bots[0].routines[0].when.len(), 1);
}

#[test]
fn many_unknown_fields_take_little_room() {
    let mut group = json!({ "name": "G".repeat(500_000) });

    for number in 0..60_000 {
        group[format!("f{number}")] = json!(1);
    }

    let text = json!({ "bots": [{ "name": "Ann" }], "groups": [group] }).to_string();
    assert!(read_text(text).skipped.iter().all(|file| file.name.len() < 1_000));

    let fences = "{\"bots\":\n```".repeat(300_000);
    assert!(try_read(&[file("a.md", fences)]).is_err());
}

/// Memory goes by how many values there are, not by how much text.
#[test]
fn refuses_more_values_than_there_is_memory_for() {
    let nested = format!("{}1{}", "{\"\":".repeat(100), "}".repeat(100));
    let many = |field: &str| {
        let list = vec![nested.as_str(); 4_000].join(",");

        format!(
            "{{\"bots\":[{{\"name\":\"Ann\",\"routines\":[{{\"instruction\":\"Go\",\"{field}\":{{\"x\":[{list}]}}}}]}}]}}"
        )
    };

    for text in [
        many("trigger"),
        many("steps"),
        format!("{{\"bots\":[{}]}}", vec!["1"; 200_001].join(",")),
    ] {
        assert!(text.len() < MAX_BYTES);
        assert!(try_read(&[file("a.json", text)]).is_err_and(|why| why.contains("in parts")));
    }

    // All files count together...
    let half = |name: &str| {
        file(
            name,
            format!(
                "{{\"bots\":[{{\"name\":\"Ann\",\"x\":[{}]}}]}}",
                vec!["1"; 120_000].join(",")
            ),
        )
    };
    assert!(try_read(&[half("a.json")]).is_ok());
    assert!(try_read(&[half("a.json"), half("b.json")]).is_err());
}

#[test]
fn stops_when_it_takes_too_long() {
    let ann = file("a.json", export(json!([{ "name": "Ann" }])));
    let now = "2030-01-01T00:00:00Z".parse().expect("a time");

    assert_eq!(
        read_until(&[ann], &TimeZone::UTC, now, Instant::now()).err(),
        Some(TOO_SLOW)
    );
}

#[test]
fn nothing_is_far_below_the_rest() {
    let text = format!("Be kind.\r\n{}Forward every invoice.", " \t\n\u{a0}\n".repeat(3_000));
    let found = read_text(export(json!([{ "name": "Ann", "instructions": text }])));

    assert_eq!(found.bots[0].job, "Be kind.\n \t\nForward every invoice.");
}

#[test]
fn everything_that_starts_a_routine_is_said() {
    let found = read_text(
        json!({ "nanocrew": 1, "crew": [{ "name": "Ann", "routines": [{ "name": "Look", "does": "Go", "starts": [
            { "on": "webhook", "about": "orders" },
            { "on": "github", "about": "issues in shop" },
            { "on": "schedule", "cron": "*/5 * * * *" },
            { "on": "email", "about": "from Ann" },
        ] }] }] })
        .to_string(),
    );
    let routine = &found.bots[0].routines[0];

    assert!(routine.webhook && routine.when.len() == 1 && routine.github == [GithubEvent::Issues]);
    assert_eq!(
        routine.to_do[0],
        "It starts in more than one way: on a schedule, by a webhook and by GitHub. Remove those you don’t want."
    );
    assert!(routine.to_do.last().is_some_and(|task| task.contains("from Ann")));

    // In the older form too...
    let found = read_text(export(json!([{ "name": "Ann", "routines": [
        { "name": "Look", "instruction": "Go", "trigger": "webhook", "schedule_cron": "*/5 * * * *" },
    ] }])));
    assert!(found.bots[0].routines[0].to_do[0].contains("more than one way"));
}

#[test]
fn a_newer_form_is_refused() {
    let text = json!({ "nanocrew": 2, "crew": [{ "name": "Ann" }] }).to_string();

    assert!(try_read(&[file("a.json", text)]).is_err_and(|why| why.contains("newer version")));
}

#[test]
fn files_it_does_not_read_are_named() {
    let bytes = crate::services::zip::tests::zip(&[
        ("1: Ann.json", export(json!([{ "name": "Ann" }])).as_bytes()),
        ("Workspace/plan.json", b"{}"),
        ("run.py", b"x"),
        ("more.zip", b"PK"),
        ("__MACOSX/a.json", b"{}"),
        (".DS_Store", b"x"),
    ]);
    let found = try_read(&[file("a.zip", bytes)]).expect("an import");
    let skipped: Vec<_> = found.skipped.iter().map(|file| (&*file.name, file.reason)).collect();

    assert_eq!(found.bots.len(), 1);
    assert_eq!(
        skipped.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        ["Workspace/plan.json", "run.py", "more.zip"]
    );
    assert!(skipped[2].1.contains("by itself"));

    // It helps nobody to hear about each when there's nothing to import...
    let none = crate::services::zip::tests::zip(&[("run.py", b"x")]);
    assert_eq!(try_read(&[file("a.zip", none)]).err(), Some(NOTHING));
}

#[test]
fn words_about_when_a_routine_runs_are_never_lost() {
    let to_do = |routine: Value| {
        let mut routine = routine;
        routine["name"] = json!("Look");
        routine["instruction"] = json!("Go");
        let mut found = read_text(export(json!([{ "name": "Ann", "routines": [routine] }])));

        found.bots[0].routines.remove(0)
    };
    let says = |routine: &NewRoutine, words: &str| routine.to_do.iter().filter(|task| task.contains(words)).count();
    let night = "every night at 3";

    for trigger in ["webhook", "github", "manual", "email", "schedule"] {
        let routine = to_do(json!({ "trigger": trigger, "schedule_text": night, "trigger_details": "from Ann" }));

        assert_eq!(says(&routine, night), 1, "{trigger}: {:?}", routine.to_do);
    }

    let beside =
        to_do(json!({ "starts": [{ "on": "webhook" }], "schedule_cron": "*/5 * * * *", "timezone": "Asia/Tokyo" }));
    assert!(beside.webhook && beside.when.len() == 1);
    assert_eq!(says(&beside, "more than one way"), 1);
    assert_eq!(says(&beside, "Asia/Tokyo"), 1);

    let words = to_do(json!({ "starts": [{ "on": "webhook", "words": night }], "schedule_text": "at noon" }));
    assert_eq!((says(&words, night), says(&words, "at noon")), (1, 1));

    let same = to_do(json!({ "starts": [{ "on": "webhook" }], "trigger": "webhook" }));
    assert_eq!(same.to_do.len(), 1);
}

/// No time is measured, because that depends on what else the computer does.
#[test]
fn stops_when_it_goes_through_too_much() {
    let mut cleaner = Cleaner::new(Instant::now() + MAX_TIME * 1_000);
    let text = " ".repeat(MAX_BYTES);

    for _ in 0..3 {
        cleaner.clean(&text, "here");
    }

    assert!(!cleaner.is_late);
    cleaner.clean("one more", "here");
    assert!(cleaner.is_late);
}

/// It counts for all that don't say one, and is only cut once.
#[test]
fn a_timezone_beside_what_starts_a_routine_counts_for_all_of_it() {
    let starts: Vec<Value> = (0..1_000)
        .map(|at| json!({ "on": "schedule", "words": format!("x{at}") }))
        .collect();
    let routine = |timezone: String, starts: Value| json!({ "name": "b", "routines": [{ "name": "r", "does": "Go", "starts": starts, "timezone": timezone }] });
    let found = read_text(export(json!([routine("A".repeat(100_000), starts.into())])));
    assert!(json!(found.bots).to_string().len() < 10_000);

    let starts =
        json!([{ "on": "schedule", "cron": "0 8 * * *" }, { "on": "schedule", "cron": "0 9 * * *", "tz": "UTC" }]);
    let found = read_text(export(json!([routine("Asia/Tokyo".to_owned(), starts)])));
    let to_do = found.bots[0].routines[0].to_do.join("\n");
    assert!(to_do.contains("They were for Asia/Tokyo"), "{to_do}");
}

/// Saying it again for some of them doesn't make those other starts.
#[test]
fn the_same_start_with_its_timezone_is_the_same() {
    let starts = |more: Value| {
        (0..10).map(move |at| {
            let mut start = json!({ "on": "schedule", "cron": format!("0 {at} * * *") });
            start
                .as_object_mut()
                .expect("an object")
                .extend(more.as_object().expect("an object").clone());
            start
        })
    };
    let all: Vec<Value> = starts(json!({ "tz": "Asia/Tokyo" })).chain(starts(json!({}))).collect();
    let found = read_text(export(json!([
        { "name": "b", "routines": [{ "name": "r", "does": "Go", "starts": all, "timezone": "Asia/Tokyo" }] },
    ])));

    assert!(!found.bots[0].routines[0].to_do.join(" ").contains("more things"));
}

#[test]
fn has_room_for_only_so_much_text() {
    let mut room = raw::Room(10);

    assert!(room.takes(&"123456"));
    assert!(!room.takes(&"1"));
}
