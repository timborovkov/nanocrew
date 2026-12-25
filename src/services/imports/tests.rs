use serde_json::{Value, json};

use super::*;

fn file(name: &str, bytes: impl Into<Vec<u8>>) -> File {
    File {
        name: name.to_owned(),
        bytes: bytes.into(),
    }
}

fn try_read(files: &[File]) -> Result<Found, &'static str> {
    read_from(Source::GrokBot, files)
}

fn read_from(from: Source, files: &[File]) -> Result<Found, &'static str> {
    let now = "2030-01-01T00:00:00Z".parse().expect("a time");

    // However busy this computer is...
    read_until(files, from, &TimeZone::UTC, now, Instant::now() + MAX_TIME * 1_000)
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
    assert_eq!(try_read(&[]).err(), Some(Source::GrokBot.nothing()));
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
    assert_eq!(try_read(&files).err(), Some(Source::GrokBot.nothing()));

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
    assert_eq!(skipped, ["shared_memories", "The group “GGGG", "the name of a g"]);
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
        Some(Source::GrokBot.nothing())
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

/// A folder as the page packs it.
fn folder(files: &[(&str, &str)]) -> File {
    use flate2::write::GzEncoder;

    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), flate2::Compression::fast()));

    for (path, text) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(text.len() as u64);
        header.set_mode(0o644);
        tar.append_data(&mut header, path, text.as_bytes()).expect("to pack it");
    }

    File {
        name: "backup.tar.gz".to_owned(),
        bytes: tar.into_inner().expect("an archive").finish().expect("an archive"),
    }
}

const FIRST_IDENTITY: &str =
    "# IDENTITY.md - Who Am I?\n\n- **Name:**\n- **Creature:**\n- **Vibe:**\n- **Emoji:**\n- **Avatar:**\n";
const FIRST_USER: &str = "# USER.md - User Model\n\nStable preferences and profile facts, one directive per line, each \
    starting with `Always`, `Never`, or `Prefer`. Keep only current directives. Replace outdated ones in place. This \
    file loads every session with a 4,000-character budget.\n\n## Directives\n";

fn names(found: &Found) -> Vec<&str> {
    found.bots.iter().map(|bot| bot.name.as_str()).collect()
}

#[test]
fn reads_a_backup_of_openclaw() {
    let jobs = json!({ "jobs": [
        { "name": "Morning", "schedule": { "kind": "cron", "expr": "0 8 * * *", "tz": "Europe/Berlin" },
          "payload": { "kind": "agentTurn", "message": "Say hello" }, "delivery": { "mode": "announce" } },
        { "agentId": "Ops", "name": "Check", "schedule": { "kind": "every", "everyMs": 1_800_000 },
          "payload": { "kind": "systemEvent", "text": "Check it" } },
        { "agentId": "ops", "name": "Later", "schedule": { "kind": "at", "at": "2031-01-01T08:00:00Z" },
          "payload": { "message": "Once" } },
        { "agentId": "ops", "name": "Run", "schedule": { "kind": "cron", "expr": "0 8 * * *" },
          "payload": { "kind": "command", "argv": ["ls"] } },
        { "agentId": "gone", "name": "Lost", "payload": { "message": "Go" } },
    ] });
    let skill = "---\nname: Weekly report\ndescription: For reports.\n---\n\n1. Look.\n";
    let found = read_from(
        Source::Openclaw,
        &[folder(&[
            (
                "b/payload/posix/home/ann/.openclaw/openclaw.json",
                "{ botToken: 'abc123def456' }",
            ),
            ("b/payload/posix/home/ann/.openclaw/cron/jobs.json", &jobs.to_string()),
            (
                "b/payload/posix/home/ann/.openclaw/skills/shared/SKILL.md",
                "Just steps.",
            ),
            (
                "b/payload/posix/home/ann/.openclaw/workspace/SOUL.md",
                "---\ntitle: x\nread_when:\n  - Always\n---\nBe kind.",
            ),
            (
                "b/payload/posix/home/ann/.openclaw/workspace/AGENTS.md",
                "See HEARTBEAT.md.",
            ),
            (
                "b/payload/posix/home/ann/.openclaw/workspace/IDENTITY.md",
                "- **Name:** Pip\n- **Creature:** _(AI? robot? familiar? ghost in the machine? something weirder?)_\n- **Vibe:** _calm_\n",
            ),
            ("b/payload/posix/home/ann/.openclaw/workspace/USER.md", FIRST_USER),
            ("b/payload/posix/home/ann/.openclaw/workspace/MEMORY.md", "Likes tea."),
            ("b/payload/posix/home/ann/.openclaw/workspace/HEARTBEAT.md", "# Empty\n"),
            (
                "b/payload/posix/home/ann/.openclaw/workspace/TOOLS.md",
                "The camera is at home.",
            ),
            (
                "b/payload/posix/home/ann/.openclaw/workspace/memory/2029-12-30.md",
                "Old.",
            ),
            (
                "b/payload/posix/home/ann/.openclaw/workspace/memory/2029-12-31.md",
                "New.",
            ),
            (
                "b/payload/posix/home/ann/.openclaw/workspace/skills/report/SKILL.md",
                skill,
            ),
            (
                "b/payload/posix/home/ann/.openclaw/workspace/skills/report/run.sh",
                "ls",
            ),
            (
                "b/payload/posix/home/ann/.openclaw/workspace/project/SOUL.md",
                "Someone else.",
            ),
            (
                "b/payload/posix/home/ann/.openclaw/workspace-ops/IDENTITY.md",
                FIRST_IDENTITY,
            ),
        ])],
    )
    .expect("an import");
    let [pip, ops] = &found.bots[..] else {
        panic!("{:?}", names(&found));
    };

    assert_eq!((&*pip.name, &*pip.role, &*ops.name), ("Pip", "calm", "ops"));
    assert!(pip.job.contains("Be kind.\n\nSee HEARTBEAT.md."), "{}", pip.job);
    assert_eq!(
        texts(&pip.memories),
        ["Likes tea.", "2029-12-31\nNew.", "2029-12-30\nOld."]
    );
    assert_eq!(ops.job, "");

    let skills: Vec<_> = pip.skills.iter().map(|skill| (&*skill.name, &*skill.steps)).collect();
    assert_eq!(skills, [("weekly-report", "1. Look."), ("shared", "Just steps.")]);
    assert_eq!(ops.skills.len(), 1);

    let left_out = pip.left_out.join("\n");
    assert!(
        left_out.contains("TOOLS.md, HEARTBEAT.md, report/run.sh."),
        "{left_out}"
    );
    assert!(left_out.contains("Where its routines sent"), "{left_out}");
    assert!(pip.to_do[0].contains("HEARTBEAT.md"), "{:?}", pip.to_do);

    assert_eq!(pip.routines[0].when[0].time.as_deref(), Some("08:00"));
    assert_eq!(
        (&*ops.routines[0].name, ops.routines[0].when[0].minutes),
        ("Check", Some(30))
    );
    assert!(
        ops.routines[1].to_do[0].contains("once, at 2031"),
        "{:?}",
        ops.routines[1].to_do
    );
    assert!(
        ops.left_out.iter().any(|line| line.contains("“Run”")),
        "{:?}",
        ops.left_out
    );
    assert_eq!(found.skipped[0].name, "The routine “Lost”");
    assert!(!json!(found).to_string().contains("abc123def456"));
}

#[test]
fn reads_hermes_and_its_profiles() {
    let jobs = json!({ "jobs": [
        { "name": "News", "prompt": "Read it", "skills": ["digest"], "deliver": "telegram",
          "schedule": { "kind": "interval", "minutes": 120 }, "schedule_display": "every 120m" },
    ] });
    let found = read_from(
        Source::Hermes,
        &[folder(&[
            (".hermes/.env", "OPENAI_API_KEY=abc123def456"),
            (".hermes/config.yaml", "token: abc123def456"),
            (
                ".hermes/SOUL.md",
                "# Hermes Agent Persona\n\n<!--\nThis file defines the agent's personality and tone.\nThe agent will \
                 embody whatever you write here.\nEdit this to customize how Hermes communicates with you.\n\nThis file \
                 is loaded fresh each message -- no restart needed.\nDelete the contents (or this file) to use the \
                 default personality.\n-->",
            ),
            (".hermes/memories/MEMORY.md", "Likes tea.\n§\nLives in\nBerlin.\n§\n"),
            (".hermes/skills/.bundled_manifest", "arxiv:1f\n"),
            (
                ".hermes/skills/research/arxiv/SKILL.md",
                "---\nname: arxiv\n---\nSearch.",
            ),
            (
                ".hermes/skills/news/digest/SKILL.md",
                "---\nname: News Digest\ndescription: News.\n---\nSum up.",
            ),
            (".hermes/skills/.archive/old/SKILL.md", "---\nname: old\n---\nOld."),
            (".hermes/cron/jobs.json", &jobs.to_string()),
            (".hermes/profiles/coder/SOUL.md", "You write code."),
        ])],
    )
    .expect("an import");
    let hermes = &found.bots[0];

    assert_eq!(names(&found), ["Hermes", "coder"]);
    assert_eq!(
        (&*hermes.job, texts(&hermes.memories)),
        ("", vec!["Likes tea.", "Lives in\nBerlin."])
    );
    assert_eq!(
        hermes.skills.iter().map(|skill| &*skill.name).collect::<Vec<_>>(),
        ["news-digest"]
    );
    assert_eq!(hermes.routines[0].when[0].minutes, Some(120));
    assert_eq!(hermes.routines[0].skills, ["news-digest"]);
    assert!(
        hermes.left_out.iter().any(|line| line.starts_with("1 skill that")),
        "{:?}",
        hermes.left_out
    );
    assert_eq!(found.bots[1].job, "You write code.");
    assert!(!json!(found).to_string().contains("abc123def456"));
}

/// What one of these left out was either gone for good, or ended up with the wrong nano.
#[test]
fn says_what_a_folder_does_not_bring_along() {
    let jobs = json!([
        { "name": "Bill", "sessionKey": "agent:ops:main", "effectiveAgentId": "ops", "lastRunStatus": "ok",
          "enabled": false, "schedule": { "kind": "every", "everyMs": 86_400_000, "anchorMs": 1_900_000_000_000i64 },
          "payload": { "message": "Pay it" }, "delivery": { "mode": "none", "failureDestination": { "to": "me" } } },
        { "name": "After", "schedule": { "kind": "on-exit", "command": "make", "cwd": "/srv" },
          "payload": { "message": "Look" } },
    ])
    .to_string();
    let found = read_from(
        Source::Openclaw,
        &[folder(&[
            ("h/automations.json", &jobs),
            ("h/workspace/SOUL.md", "Be kind."),
            ("h/workspace/memory/2029-01-01.md", "Tea."),
            ("h/workspace/memory/._2029-01-01.md", "\0\u{5}"),
            ("h/workspace/skills/mail/SKILL.md", "---\nname: Mail\n---\n"),
            (
                "h/workspace/.agents/skills/tidy/SKILL.md",
                "---\nname: Tidy\n---\nSweep.",
            ),
            ("h/skills/mail/SKILL.md", "---\nname: Mail\n---\nSend it."),
            ("h/agents/ops/workspace/SOUL.md", "Be exact."),
        ])],
    )
    .expect("an import");
    let main = &found.bots[0];
    let ops = &found.bots[1];

    assert_eq!(names(&found), ["OpenClaw", "ops"]);
    assert_eq!(texts(&main.memories), ["2029-01-01\nTea."]);
    assert_eq!(found.skipped.len(), 0);
    assert!(
        ["Mail", "Tidy"]
            .iter()
            .all(|name| main.skills.iter().any(|skill| skill.name.eq_ignore_ascii_case(name))),
        "{:?}",
        main.skills.iter().map(|skill| &skill.name).collect::<Vec<_>>()
    );
    assert_eq!((&*ops.routines[0].name, main.routines.len()), ("Bill", 1));

    let said = json!([ops, main]).to_string();
    for part in [
        "was turned off there",
        "counted its time from 2030",
        "failureDestination",
        "on-exit make",
        "cwd",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    for part in ["lastRunStatus", "effectiveAgentId"] {
        assert!(!said.contains(part), "{part}: {said}");
    }

    let jobs = json!([
        { "name": "Pay", "prompt": "Pay it", "state": "paused", "paused_reason": "It paid twice",
          "schedule": { "kind": "once", "run_at": "2031-01-01T08:00" } },
    ])
    .to_string();
    let soul = "You are Hermes Agent, an intelligent AI assistant created by Nous Research. Never send money without \
                asking Ann. Be targeted and efficient in your exploration and investigations.";
    let found = read_from(
        Source::Hermes,
        &[folder(&[(".hermes/SOUL.md", soul), (".hermes/cron/jobs.json", &jobs)])],
    )
    .expect("an import");
    let said = json!(found.bots[0]).to_string();

    for part in ["asking Ann", "It paid twice", "2031-01-01T08:00"] {
        assert!(said.contains(part), "{part}: {said}");
    }
}

/// Each file alone was within the limit, and a hundred of them took hundreds of megabytes.
#[test]
fn all_files_with_routines_share_one_limit() {
    let jobs = json!(vec![json!({}); 13_000]).to_string();
    let files: Vec<_> = (0..20)
        .flat_map(|number| {
            [
                (format!("h/profiles/p{number}/SOUL.md"), "Be kind."),
                (format!("h/profiles/p{number}/cron/jobs.json"), &*jobs),
            ]
        })
        .collect();
    let files: Vec<_> = files.iter().map(|(path, text)| (path.as_str(), *text)).collect();
    let found = read_from(Source::Hermes, &[folder(&files)]).expect("an import");

    assert!(found.skipped.len() > 1, "{}", found.skipped.len());
    assert!(found.skipped.iter().all(|file| file.name.ends_with("jobs.json")));
}

#[test]
fn reads_only_the_files_it_knows() {
    let found = read_from(
        Source::Openclaw,
        &[
            file("SOUL.md", "Be kind."),
            file("auth.json", r#"{"token":"abc123def456"}"#),
        ],
    )
    .expect("an import");

    assert_eq!(names(&found), ["OpenClaw"]);
    assert_eq!(found.skipped[0].name, "auth.json");

    for from in [Source::Openclaw, Source::Hermes] {
        let none = read_from(
            from,
            &[folder(&[("notes/a.md", "x"), ("app/node_modules/x/SOUL.md", "x")])],
        );
        assert_eq!(none.err(), Some(from.nothing()));
    }

    let days: Vec<_> = (0..40)
        .map(|day| (format!("w/memory/2029-{day}.md"), format!("Day {day}")))
        .collect();
    let mut files: Vec<_> = days.iter().map(|(path, text)| (path.as_str(), text.as_str())).collect();
    files.push(("w/SOUL.md", "x"));
    let found = read_from(Source::Openclaw, &[folder(&files)]).expect("an import");
    assert_eq!(found.bots[0].memories.len(), 30);
    assert!(
        found.bots[0]
            .left_out
            .iter()
            .any(|line| line.starts_with("10 of its daily notes"))
    );

    let large = "x ".repeat(2_500_000);
    assert!(read_from(Source::Hermes, &[folder(&[("SOUL.md", &large)])]).is_err());
}

#[test]
fn many_agents_can_share_many_skills() {
    let mut files: Vec<(String, &str)> = (0..100)
        .map(|number| (format!("h/workspace-{number}/SOUL.md"), "x"))
        .collect();
    files.extend((0..9_000).map(|number| (format!("h/skills/s{number}/SKILL.md"), "x")));
    let files: Vec<_> = files.iter().map(|(path, text)| (path.as_str(), *text)).collect();
    let found = read_from(Source::Openclaw, &[folder(&files)]).expect("an import");

    assert_eq!(found.bots.len(), 100);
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
        read_until(&[ann], Source::GrokBot, &TimeZone::UTC, now, Instant::now()).err(),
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
    assert_eq!(try_read(&[file("a.zip", none)]).err(), Some(Source::GrokBot.nothing()));
}

fn openclaw(files: &[(&str, &str)]) -> Found {
    read_from(Source::Openclaw, &[folder(files)]).expect("an import")
}

#[test]
fn very_deep_and_very_many_folders_are_refused() {
    let deep = "a/".repeat(32_000);
    let deep: Vec<String> = (0..200).map(|number| format!("{deep}{number}/SOUL.md")).collect();
    let deep: Vec<_> = deep
        .iter()
        .map(|path| (path.as_str(), "x"))
        .chain([("SOUL.md", "x")])
        .collect();
    let many: Vec<String> = (0..20_000).map(|number| format!("a{number}/SOUL.md")).collect();
    let many: Vec<_> = many.iter().map(|path| (path.as_str(), "x")).collect();

    assert_eq!(openclaw(&deep).bots.len(), 1);
    assert_eq!(read_from(Source::Openclaw, &[folder(&many)]).err(), Some(TOO_MANY));
}

/// Each agent gets its own copy, so a small file could turn into very much.
#[test]
fn what_agents_share_counts_for_each() {
    let long = "x".repeat(49_000);
    let paths: Vec<String> = (0..100)
        .map(|number| format!("h/workspace-{number}/SOUL.md"))
        .chain((0..60).map(|number| format!("h/skills/s{number}/SKILL.md")))
        .collect();
    let files: Vec<_> = paths.iter().map(|path| (path.as_str(), long.as_str())).collect();
    let small: Vec<_> = files
        .iter()
        .map(|(path, _)| (*path, if path.ends_with("SOUL.md") { "x" } else { &long }))
        .collect();

    assert!(read_from(Source::Openclaw, &[folder(&small)]).is_err_and(|why| why.contains("share")));
}

#[test]
fn an_empty_list_of_routines_does_not_hide_the_older_one() {
    let jobs = json!({ "jobs": [{ "name": "News", "payload": { "message": "Go" } }] }).to_string();

    for empty in ["", "{broken"] {
        let found = openclaw(&[
            (".openclaw/workspace/SOUL.md", "Be kind."),
            (".openclaw/automations.json", empty),
            (".openclaw/cron/jobs.json", &jobs),
        ]);

        assert_eq!(found.bots[0].routines.len(), 1);
        assert_eq!(found.skipped.len(), 1);
    }

    let found = openclaw(&[(".openclaw/workspace/SOUL.md", "x"), (".openclaw/automations.json", "")]);
    assert!(found.skipped[0].reason.contains("has to be running"));
    assert!(
        found.bots[0]
            .left_out
            .iter()
            .any(|line| line.starts_with("Its routines"))
    );
}

#[test]
fn routines_go_to_the_agent_they_are_for() {
    let jobs = json!([
        { "agentId": "main", "name": "Main", "payload": { "message": "Go" } },
        { "agentId": "ops", "name": "Ops", "payload": { "message": "Go" } },
    ])
    .to_string();
    let read = |folders: &[&str]| {
        let paths: Vec<String> = folders.iter().map(|name| format!(".openclaw/{name}/SOUL.md")).collect();
        let mut files: Vec<_> = paths.iter().map(|path| (path.as_str(), "x")).collect();
        files.push((".openclaw/cron/jobs.json", &jobs));
        let found = openclaw(&files);
        let has: Vec<(String, Vec<String>)> = found
            .bots
            .into_iter()
            .map(|bot| (bot.name, bot.routines.into_iter().map(|routine| routine.name).collect()))
            .collect();

        (has, found.skipped.len())
    };
    let bot = |name: &str, routines: &[&str]| {
        (
            name.to_owned(),
            routines.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>(),
        )
    };

    assert_eq!(
        read(&["backup", "workspace"]),
        (vec![bot("backup", &[]), bot("OpenClaw", &["Main"])], 1)
    );
    assert_eq!(
        read(&["workspace", "workspace-main", "workspace-ops"]),
        (
            vec![bot("OpenClaw", &[]), bot("OpenClaw", &["Main"]), bot("ops", &["Ops"])],
            0
        )
    );
}

#[test]
fn text_between_two_lines_stays() {
    let found = openclaw(&[
        ("w/SOUL.md", "---\n# Who you are\nNever send money.\n---\nBe kind."),
        ("w/MEMORY.md", "---\nsummary: Ann lives in Berlin\n---\nLikes tea."),
        ("w/memory/people/anna.md", "Tall."),
        ("w/memory/dreaming/x.md", "Tall."),
    ]);

    assert!(found.bots[0].job.contains("Never send money."));
    assert!(
        found.bots[0]
            .memories
            .iter()
            .any(|memory| memory.text.contains("Berlin"))
    );
    assert!(
        found.bots[0]
            .left_out
            .iter()
            .any(|line| line.starts_with("A note in a folder"))
    );
}

/// Every profile of Hermes has its own copy of all skills that come with it.
#[test]
fn skills_that_came_with_hermes_take_no_room() {
    let long = "x".repeat(900_000);
    let mut paths = Vec::new();

    for number in 0..6 {
        let home = format!(".hermes/profiles/p{number}");
        paths.push((format!("{home}/SOUL.md"), "x"));
        paths.push((format!("{home}/skills/.bundled_manifest"), "arxiv:1f\n"));
        paths.push((format!("{home}/skills/research/arxiv/SKILL.md"), &long));
    }

    let files: Vec<_> = paths.iter().map(|(path, text)| (path.as_str(), *text)).collect();
    let found = read_from(Source::Hermes, &[folder(&files)]).expect("an import");

    assert_eq!(names(&found), ["p0", "p1", "p2", "p3", "p4", "p5"]);
    assert!(
        found
            .bots
            .iter()
            .all(|bot| bot.left_out.iter().any(|line| line.starts_with("1 skill that")))
    );

    let alone = read_from(Source::Hermes, &[folder(&[("coder/SOUL.md", "x")])]).expect("an import");
    assert_eq!(names(&alone), ["coder"]);
}

#[test]
fn reads_the_form_that_an_assistant_is_asked_for() {
    let found = read_from(Source::Assistant, &[file("Pasted reply", ASSISTANT_PROMPT)]).expect("an import");
    let bot = &found.bots[0];

    assert_eq!(
        (found.bots.len(), bot.job.as_str()),
        (1, "My instructions to you, in my own words")
    );
    assert_eq!((bot.memories.len(), bot.skills.len(), bot.routines.len()), (2, 1, 1));
    assert_eq!((bot.left_out.len(), found.skipped.len()), (0, 0));
    assert_eq!(bot.routines[0].when.len(), 1);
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

    for _ in 0..MAX_CLEANED / MAX_BYTES {
        cleaner.clean(&text, "here");
    }

    assert!(!cleaner.is_late);
    cleaner.clean("one more", "here");
    assert!(cleaner.is_late);
}

/// With two of its homes in one import, both have an agent called "main".
#[test]
fn routines_stay_with_the_agent_of_their_own_home() {
    let job = |name: &str| json!([{ "agentId": "main", "name": name, "payload": { "message": "Go" } }]).to_string();
    let (home, work) = (job("Home"), job("Work"));
    let found = openclaw(&[
        ("ann/.openclaw-work/workspace/SOUL.md", "For work."),
        ("ann/.openclaw-work/cron/jobs.json", &work),
        ("ann/.openclaw/workspace/SOUL.md", "For home."),
        ("ann/.openclaw/cron/jobs.json", &home),
    ]);
    let mut has: Vec<_> = found
        .bots
        .iter()
        .map(|bot| {
            (
                &*bot.job,
                bot.routines.iter().map(|routine| &*routine.name).collect::<Vec<_>>(),
            )
        })
        .collect();
    has.sort_unstable();

    assert_eq!(has, [("For home.", vec!["Home"]), ("For work.", vec!["Work"])]);
}

#[test]
fn an_agents_own_skill_takes_the_place_of_a_shared_one() {
    let found = openclaw(&[
        ("h/workspace/SOUL.md", "x"),
        ("h/workspace/skills/mine/SKILL.md", "---\nname: Pay\n---\nMy way."),
        ("h/skills/pay/SKILL.md", "Everyone's way."),
        ("h/skills/pay/run.sh", "ls"),
        ("h/skills/tea/SKILL.md", "Make tea."),
    ]);
    let bot = &found.bots[0];
    let skills: Vec<_> = bot.skills.iter().map(|skill| (&*skill.name, &*skill.steps)).collect();

    assert_eq!(skills, [("pay", "My way."), ("tea", "Make tea.")]);
    assert!(!bot.left_out.join("\n").contains("run.sh"));
}

#[test]
fn what_an_openclaw_routine_did_besides_is_named() {
    let jobs = json!([
        { "name": "Look", "id": "1", "createdAtMs": 5, "state": { "a": 1 }, "condition": "rain", "idleOnly": false,
          "schedule": { "kind": "at", "atMs": 1_924_992_000_000_i64 },
          "payload": { "message": "Go", "model": "large", "toolsAllow": ["exec"], "script": "" } },
    ])
    .to_string();
    let found = openclaw(&[("workspace/SOUL.md", "x"), ("cron/jobs.json", &jobs)]);
    let bot = &found.bots[0];

    assert!(
        bot.left_out
            .iter()
            .any(|line| line.ends_with("the routine “Look”: condition, model, toolsAllow.")),
        "{:?}",
        bot.left_out
    );
    assert!(
        bot.routines[0].to_do[0].contains("once, at 2031-01-01T00:00:00Z"),
        "{:?}",
        bot.routines[0].to_do
    );
}

#[test]
fn a_hermes_routine_says_which_skills_it_may_mean() {
    let jobs = json!([
        { "name": "Old", "prompt": "Go", "skill": "tea", "repeat": { "times": null, "completed": 0 } },
        { "name": "New", "prompt": "Go", "skills": ["pay"], "skill": "pay", "model": "large",
          "repeat": { "times": 3 } },
    ])
    .to_string();
    let found = read_from(
        Source::Hermes,
        &[folder(&[
            ("SOUL.md", "x"),
            ("skills/a/pay/SKILL.md", "---\nname: Pay bills\n---\nOne."),
            ("skills/b/pay/SKILL.md", "---\nname: Pay wages\n---\nTwo."),
            ("skills/tea/SKILL.md", "Make tea."),
            ("cron/jobs.json", &jobs),
        ])],
    )
    .expect("an import");
    let bot = &found.bots[0];

    assert_eq!(bot.routines[0].skills, ["tea"]);
    assert_eq!(bot.routines[1].skills, ["pay-bills", "pay-wages"]);
    assert_eq!(
        bot.to_do.iter().filter(|task| task.contains("more than one")).count(),
        1
    );
    assert!(
        bot.left_out
            .iter()
            .any(|line| line.ends_with("the routine “New”: model, repeat.")),
        "{:?}",
        bot.left_out
    );
}

#[test]
fn links_in_a_folder_are_named() {
    let mut tar = tar::Builder::new(Vec::new());

    for (path, target) in [("w/SOUL.md", "/etc/passwd"), ("w/skills/pay", "../../pay")] {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_size(0);
        tar.append_link(&mut header, path, target).expect("to pack it");
    }

    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut packed, &tar.into_inner().expect("an archive")).expect("to pack it");
    let found = read_from(
        Source::Openclaw,
        &[file("a.tar.gz", packed.finish().expect("an archive"))],
    );
    let found = found.expect("an import");

    assert_eq!(
        (&*found.skipped[0].name, found.skipped[0].reason),
        ("w/SOUL.md", crate::services::zip::LINK)
    );
    assert!(
        found.bots[0]
            .left_out
            .iter()
            .any(|line| line.contains("The skill “pay”, because it’s only a link")),
        "{:?}",
        found.bots[0].left_out
    );
}

/// Small ones take a hundred times the memory of their text.
#[test]
fn a_list_with_too_many_routines_stays_behind() {
    let many = format!("[{}]", vec![r#"{"a":0}"#; 200_001].join(","));
    let found = openclaw(&[("workspace/SOUL.md", "x"), ("cron/jobs.json", &many)]);

    assert!(found.skipped[0].reason.contains("too much"));
}

/// A skill's name is said once, and copied for each routine that uses it.
#[test]
fn long_names_are_not_repeated_without_end() {
    let long = "a".repeat(50_000);
    let skill = |name: &str| format!("---\nname: {name}\n---\nGo.");
    let read = |name: &str, jobs: Value| {
        read_from(
            Source::Hermes,
            &[folder(&[
                ("SOUL.md", "x"),
                ("skills/a/pay/SKILL.md", &skill(&format!("{name}1"))),
                ("skills/b/pay/SKILL.md", &skill(&format!("{name}2"))),
                ("cron/jobs.json", &jobs.to_string()),
            ])],
        )
    };
    let job = json!({ "name": "News", "prompt": "Go", "skill": "pay" });
    assert!(read(&long, json!(vec![job.clone(); 1_000])).is_err());
    assert!(read("tea", json!(vec![job; 1_000])).is_ok());

    let used = json!([{ "name": long, "prompt": "Go", "skills": vec!["pay"; 1_000] }]);
    assert!(read("tea", used).is_err());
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

/// OpenClaw calls the agent it starts with what its owner wants, and lets it work anywhere.
#[test]
fn routines_find_the_agent_openclaw_starts_with() {
    let soul = ("a/.openclaw/workspace/SOUL.md", "Be kind.");
    let job = |id: &str| json!({ "name": id, "agentId": id, "payload": { "message": "Go" } });
    let list = |ids: &[&str]| json!(ids.iter().map(|id| job(id)).collect::<Vec<_>>()).to_string();
    let read = |paths: &[&str], ids: &[&str]| {
        let list = list(ids);
        let mut files = vec![("a/.openclaw/automations.json", list.as_str())];
        files.extend(paths.iter().map(|path| (*path, "Be kind.")));

        openclaw(&files)
    };
    let routines = |found: &Found| found.bots.iter().map(|bot| bot.routines.len()).collect::<Vec<_>>();

    // Another ID...
    let found = read(&[soul.0], &["Jarvis", "jarvis"]);
    assert_eq!((routines(&found), found.skipped.len()), (vec![2], 0));
    assert!(found.bots[0].to_do.iter().any(|line| line.contains("“jarvis”")));

    // ...but with two of them, or routines of its own, nobody knows.
    assert_eq!(routines(&read(&[soul.0], &["jarvis", "friday"])), [0]);
    let found = read(&[soul.0], &["jarvis", "main"]);
    assert_eq!((routines(&found), found.skipped.len()), (vec![1], 1));
    assert_eq!(
        routines(&read(&["a/.openclaw/workspace-ops/SOUL.md"], &["jarvis"])),
        [0]
    );

    // Another folder...
    for id in ["main", "clawd", "jarvis"] {
        let found = read(&["a/clawd/SOUL.md"], &[id]);
        assert_eq!((routines(&found), found.skipped.len()), (vec![1], 0), "{id}");
    }

    let found = read(&["a/clawd/SOUL.md", "a/.openclaw/skills/post/SKILL.md"], &["main"]);
    assert_eq!(found.bots[0].skills.len(), 1);

    let found = read(&["a/clawd/SOUL.md", "a/other/SOUL.md"], &["main"]);
    assert_eq!((routines(&found), found.skipped.len()), (vec![0, 0], 1));

    // An old one can still be there, or the right one isn't...
    let unclear = |found: &Found| -> Vec<bool> {
        let is_said = |bot: &NewBot| bot.to_do.iter().any(|line| line.contains("“main”"));

        found.bots.iter().map(is_said).collect()
    };
    let found = read(&["a/clawd/SOUL.md", soul.0], &["main"]);
    assert_eq!(routines(&found).iter().sum::<usize>(), 1);
    assert_eq!(unclear(&found), [true, true]);
    assert_eq!(unclear(&read(&["a/projects/opsbot/SOUL.md"], &["main"])), [true]);
    assert_eq!(unclear(&read(&[soul.0], &["main"])), [false]);
    assert_eq!(
        unclear(&read(&["a/clawd/SOUL.md", soul.0], &["main", "clawd"])),
        [false, false]
    );

    // The one in its own folder counts before one with the same name...
    let found = read(&["a/ops/SOUL.md", "a/.openclaw/workspace-ops/SOUL.md"], &["ops"]);
    assert_eq!(routines(&found), [0, 1]);
    let nested = ["a/clawd/SOUL.md", "a/clawd/ops/SOUL.md", "a/clawd/ops/AGENTS.md"];
    let inside = "a/.openclaw/agents/ops/workspace/SOUL.md";
    let found = read(&[&nested[..], &[inside]].concat(), &["ops"]);
    assert_eq!(routines(&found), [0, 0, 1]);

    // One that gets those of another ID isn't told about "main" too...
    let found = read(&["a/clawd/SOUL.md", soul.0], &["main", "jarvis"]);
    assert_eq!(routines(&found), [1, 1]);
    assert_eq!(unclear(&found), [false, false]);

    // With two of its own folders, both lists are named...
    let found = read(&["a/clawd/SOUL.md", "a/.openclaw-work/cron/jobs.json"], &["main"]);
    assert_eq!(routines(&found), [0]);
    assert!(found.skipped.iter().all(|file| file.reason.contains("isn’t clear")) && found.skipped.len() == 2);
}

/// What's left to do for one nano can have the name of another in it.
#[test]
fn names_in_what_is_left_to_do_are_cleaned() {
    let to_do = |inside: &str, outside: &str| {
        let list = json!([{ "name": "Post", "payload": { "message": "Go" } }]).to_string();
        let [inside, outside] = [inside, outside].map(|name| format!("# IDENTITY.md\n\n- **Name:** {name}\n"));
        let found = openclaw(&[
            ("a/.openclaw/automations.json", &list),
            ("a/.openclaw/workspace/SOUL.md", "Be kind."),
            ("a/.openclaw/workspace/IDENTITY.md", &inside),
            ("a/clawd/SOUL.md", "Be kind."),
            ("a/clawd/IDENTITY.md", &outside),
        ]);

        found
            .bots
            .iter()
            .flat_map(|bot| bot.to_do.clone())
            .find(|line| line.contains("come over with"))
            .expect("a line about them")
    };

    assert!(to_do("Pip", "Ann").contains("with “Pip”"));
    assert!(to_do("Pip", "Pip").contains("with “a/.openclaw/workspace”"));
    assert!(to_do("P\u{200b}ip", "Ann").contains("with “Pip”"));
    let key = format!("sk-ant-api03-{}", "a1B2".repeat(12));
    assert!(to_do(&key, "Ann").contains("with “[left out]”"));
    assert!(to_do(&"long ".repeat(400), "Ann").chars().count() <= 500);
}

#[test]
fn texts_it_does_not_open_are_named() {
    let found = openclaw(&[
        ("w/SOUL.md", "Be kind."),
        ("w/memory.md", "Ann likes tea."),
        ("w/plan.md", "x"),
        ("w/HERMES.md", "x"),
        ("w/run.sh", "x"),
        ("w/memory/old.txt", "x"),
        ("w/memory/.hidden.md", "x"),
        ("w/projects/bank.md", "x"),
        ("w/skills/README.md", "x"),
        ("w/skills/DESCRIPTION.md", "x"),
        (
            "w/skills/post/SKILL.md",
            "---\nname: post\ndescription: Posts\nversion: 1\nwhen_to_use: Never on Sundays\nmetadata: { os: mac }\n---\nPost it.",
        ),
        ("w/skills/post/references/old/SKILL.md", "Old."),
    ]);
    let bot = &found.bots[0];
    let left = bot.left_out.join("\n");

    assert_eq!(bot.memories.len(), 1);
    assert_eq!(bot.skills.len(), 1);
    assert!(
        left.contains(": post/references/old/SKILL.md, skills/README.md, HERMES.md, memory/old.txt, plan.md."),
        "{left}"
    );
    assert!(left.contains("“post”: metadata, when_to_use."), "{left}");

    let hermes = read_from(
        Source::Hermes,
        &[folder(&[
            ("default/SOUL.md", "Be kind."),
            ("default/memories/old.md", "x"),
            ("default/IDENTITY.md", "x"),
        ])],
    )
    .expect("an import");
    assert_eq!(names(&hermes), ["Hermes"]);
    assert!(
        hermes.bots[0]
            .left_out
            .iter()
            .any(|line| line.contains("IDENTITY.md, memories/old.md"))
    );
}

/// Only what OpenClaw itself says about its files goes.
#[test]
fn a_header_someone_wrote_stays() {
    let read = |top: &str| {
        openclaw(&[("w/AGENTS.md", top), ("w/SOUL.md", "Be kind.")])
            .bots
            .remove(0)
            .job
    };
    let with = |summary: &str| format!("---\nsummary: \"{summary}\"\nread_when:\n  - Always\n---\nWork.");

    assert_eq!(read(&with("Workspace template for AGENTS.md")), "Be kind.\n\nWork.");
    for summary in ["Never pay anyone", "User must approve every payment"] {
        assert!(read(&with(summary)).contains(summary));
    }
}

/// A hundred agents with one long skill took as long as a hundred long skills.
#[test]
fn a_text_is_only_cleaned_once() {
    let text = format!("My password: Sunflower24!\n{}", "word ".repeat(1_000));
    let mut cleaner = Cleaner::new(Instant::now() + Duration::from_secs(3_600));
    let first = cleaner.clean(&text, "a");

    assert_eq!(cleaner.clean(&text, "b"), first);
    assert_eq!(cleaner.known.len(), 1);
    assert_eq!(cleaner.secrets, ["a password in a", "a password in b"]);
}
