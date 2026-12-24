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

    read(files, from, &TimeZone::UTC, now)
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

    assert_eq!(bot.name, "its name");
    assert_eq!(
        bot.job,
        "what it's for in one sentence, or empty\n\nall its instructions and standing rules"
    );
    assert_eq!(
        texts(&bot.memories),
        ["one thing it remembers", "one thing it knows about me"]
    );
    assert_eq!((bot.skills.len(), bot.routines.len(), found.groups.len()), (1, 1, 1));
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
            "its instructions",
            "its memory",
            "the skill “Mail”",
            "the description of the skill “Mail”",
            "the routine “Daily”",
            "what starts the routine “Daily”"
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
    assert_eq!(found.secrets, ["the name of a group", "the name of a file"]);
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
fn no_file_takes_long_or_comes_to_much() {
    let many = vec!["b"; 250_000];
    let numbered = |start: &str| (0..60_000).map(|number| format!("{start}{number}")).collect::<Vec<_>>();
    let part = json!({ "export_id": "1", "name": "Ann", "instructions": "Do it", "description": "d" });
    let names: Vec<_> = (0..100)
        .map(|number| json!({ "name": format!("{number}{}", "É".repeat(5_000)) }))
        .collect();
    let one_id: Vec<_> = (0..99)
        .map(|number| json!({ "id": 1, "name": format!("{number}{}", "É".repeat(5_000)) }))
        .chain(vec![json!({ "id": 1, "name": "Ann" }); 10_000])
        .collect();
    let started = Instant::now();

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
        json!({ "bots": [{ "name": "Ann", "instructions": "pin: a ".repeat(140_000) }] }),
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

    assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());
}

#[test]
fn thousands_of_files_are_counted() {
    let files: Vec<_> = (0..60_000).map(|number| file(&format!("{number}.json"), "x")).collect();
    let started = Instant::now();
    assert_eq!(try_read(&files).err(), Some(Source::GrokBot.nothing()));

    let whole = file("ann.json", export(json!([{ "name": "Ann" }])));
    let found = try_read(&files.into_iter().chain([whole]).collect::<Vec<_>>()).expect("an import");
    assert_eq!((found.skipped.len(), &*found.skipped[50].name), (51, "59950 more"));
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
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
    let started = Instant::now();
    assert!(read_text(text).skipped.iter().all(|file| file.name.len() < 1_000));

    let fences = "{\"bots\":\n```".repeat(300_000);
    assert!(try_read(&[file("a.md", fences)]).is_err());
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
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
                "---\ntitle: x\n---\nBe kind.",
            ),
            (
                "b/payload/posix/home/ann/.openclaw/workspace/AGENTS.md",
                "See HEARTBEAT.md.",
            ),
            (
                "b/payload/posix/home/ann/.openclaw/workspace/IDENTITY.md",
                "- **Name:** Pip\n- **Creature:** (a robot?)\n- **Vibe:** _calm_\n",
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
    assert!(left_out.contains("TOOLS.md, report/run.sh."), "{left_out}");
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
                "# Hermes Agent Persona\n\n<!--\nThis file defines the agent's personality and tone.\nDelete the \
                 contents (or this file) to use the default personality.\n-->",
            ),
            (".hermes/memories/MEMORY.md", "Likes tea.\n§\nLives in\nBerlin.\n§\n"),
            (".hermes/skills/.bundled_manifest", "arxiv:1f\n"),
            (
                ".hermes/skills/research/arxiv/SKILL.md",
                "---\nname: arxiv\n---\nSearch.",
            ),
            (
                ".hermes/skills/news/digest/SKILL.md",
                "---\nname: digest\ndescription: News.\n---\nSum up.",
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
        ["digest"]
    );
    assert_eq!(hermes.routines[0].when[0].minutes, Some(120));
    assert_eq!(hermes.routines[0].skills, ["digest"]);
    assert!(
        hermes.left_out.iter().any(|line| line.starts_with("1 skill that")),
        "{:?}",
        hermes.left_out
    );
    assert_eq!(found.bots[1].job, "You write code.");
    assert!(!json!(found).to_string().contains("abc123def456"));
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
fn many_agents_and_skills_do_not_take_long() {
    let started = Instant::now();
    let mut files: Vec<(String, &str)> = (0..100)
        .map(|number| (format!("h/workspace-{number}/SOUL.md"), "x"))
        .collect();
    files.extend((0..9_000).map(|number| (format!("h/skills/s{number}/SKILL.md"), "x")));
    let files: Vec<_> = files.iter().map(|(path, text)| (path.as_str(), *text)).collect();
    let found = read_from(Source::Openclaw, &[folder(&files)]).expect("an import");

    assert_eq!(found.bots.len(), 100);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}
