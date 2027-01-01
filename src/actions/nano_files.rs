//! Saves a nano as a file, for someone to give away. Nobody else gets it: it's a download, and no tool makes one.
//! `services::imports::nano_file` has the format, and an import brings one in.

use std::collections::HashSet;

use laravel::task;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::actions::{imports, memories, routines, skills, spaces};
use crate::models::{Nano, PICTURES, Person, User};
use crate::services::approvals::Site;
use crate::services::imports::NewBot;
use crate::services::imports::nano_file::{Cleaned, FileLook, FileRoutine, FileSkill, NanoFile, schedule};
use crate::services::own_sites;

/// All that one person may put in a nano's file, to look through and pick from.
#[derive(Serialize)]
pub struct Draft {
    #[serde(flatten)]
    nano: NewBot,
    had_hidden: bool,
    /// Whether someone else wrote some of the profile, or a nano did and nobody said yet that it looks right.
    by_others: bool,
    /// Stands for all of it, so nothing goes in a file that they didn't have on the page.
    seen: String,
}

/// A file to save.
#[derive(Serialize)]
pub struct Made {
    name: String,
    text: String,
}

/// What there is, and what of it stays here.
struct Offer {
    cleaned: Cleaned,
    left_out: Vec<String>,
}

/// Show someone what could go in a file, or say why there can't be one.
pub async fn draft(nano: &Nano, user: &User) -> laravel::Result<Result<Draft, &'static str>> {
    Ok(offer(nano, user).await?.map(|offer| {
        let seen = offer.fingerprint();
        let Offer { cleaned, left_out } = offer;

        Draft {
            seen,
            by_others: !nano.is_in_words_of(user.into()),
            had_hidden: cleaned.had_hidden,
            nano: cleaned.nano.shown(left_out, cleaned.secrets),
        }
    }))
}

/// Make the file with what they chose, by the IDs in the draft.
pub async fn make(
    nano: &Nano,
    user: &User,
    chosen: &HashSet<&str>,
    seen: &str,
) -> laravel::Result<Result<Made, &'static str>> {
    let offer = match offer(nano, user).await? {
        Ok(offer) => offer,
        Err(refusal) => return Ok(Err(refusal)),
    };

    if offer.fingerprint() != seen {
        return Ok(Err(
            "Something changed since you looked. This is how it is now, so pick again.",
        ));
    }

    let nano = offer.cleaned.nano.only(chosen);

    Ok(nano.write().map(|text| Made {
        name: file_name(&nano.name),
        text,
    }))
}

impl Offer {
    fn fingerprint(&self) -> String {
        let text = json!([self.cleaned.nano, self.left_out]).to_string();

        Sha256::digest(text.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

/// Everything this person may give away. A skill is only ever its owner's, and so is a routine. What the nano
/// knows from others is theirs to pass on, and what's marked may hold a stranger's words that nobody has read.
async fn offer(nano: &Nano, user: &User) -> laravel::Result<Result<Offer, &'static str>> {
    let turn = imports::turn().await?;
    let person = Person::from(user);
    let now = laravel::now().timestamp();
    let mut left_out = LeftOut::default();
    let picture = nano.picture.as_deref();
    let character = picture.filter(|name| PICTURES.contains(name));

    if picture.is_some() && character.is_none() {
        left_out
            .0
            .push("Its picture, because it may show someone. It gets a pattern in the same colour.".to_owned());
    }

    let mut file = NanoFile {
        name: nano.name.clone(),
        role: nano.role.clone(),
        introduction: nano.introduction.clone(),
        instructions: nano.job.clone(),
        look: FileLook {
            color: nano.color.clone(),
            pattern: nano.glyph,
            character: character.map(str::to_owned),
            ..FileLook::default()
        },
        ..NanoFile::default()
    };

    let mut unchecked = 0;

    for skill in skills::usable(nano, person).await? {
        if skill.unchecked {
            unchecked += 1;

            continue;
        }

        let contents = skills::Contents::of(&skill).await?;
        let files: Vec<String> = contents.files.into_iter().map(|file| file.path).collect();

        file.skills.push(FileSkill {
            name: contents.name,
            description: contents.description,
            steps: contents.steps,
            files_left_out: files,
            ..FileSkill::default()
        });
    }

    left_out.add(unchecked, "skill", "skills", UNCHECKED);

    let zone = user.zone();
    let (mut unchecked, mut others, mut over, mut waiting, mut checks) = (0, 0, 0, 0, 0);

    for routine in routines::of(nano.id).await? {
        if Person::from(&routine) != person {
            others += 1;
        } else if routine.is_marked() || routine.on_behalf.is_some() {
            unchecked += 1;
        } else if routine.is_over(now) {
            over += 1;
        } else if routine.wait_until.is_some() {
            waiting += 1;
        } else {
            // A command is about this computer, and someone else would run it unread...
            checks += usize::from(routine.check_command.is_some());
            let has_clock = routine
                .timers
                .iter()
                .any(|timer| timer.schedule.follows_the_clock() || timer.schedule.is_once());
            let timezone = zone.iana_name().filter(|_| has_clock).unwrap_or_default();

            file.routines.push(FileRoutine {
                schedules: routine.timers.written(&zone).iter().map(schedule).collect(),
                timezone: timezone.to_owned(),
                webhook: routine.webhook_id.is_some(),
                github: routine
                    .github_id
                    .iter()
                    .flat_map(|_| &routine.github_events.0)
                    .filter_map(|event| json!(event).as_str().map(str::to_owned))
                    .collect(),
                only_when: routine.only_when.0,
                name: routine.name,
                instruction: routine.instruction,
                ..FileRoutine::default()
            });
        }
    }

    left_out.add(unchecked, "routine", "routines", UNCHECKED);
    left_out.add(others, "routine", "routines", "someone else in the space set up");
    left_out.add(over, "reminder", "reminders", "had only one time, which has passed");
    left_out.add(
        waiting,
        "routine",
        "routines",
        "had something to wait for until a deadline",
    );
    left_out.add(
        checks,
        "command",
        "commands",
        "checked first whether a routine had anything to do",
    );

    let (mut unchecked, mut others) = (0, 0);

    for memory in memories::own(nano).await? {
        if memory.writer_id != person.id() {
            others += 1;
        } else if memory.unchecked {
            unchecked += 1;
        } else {
            file.memories.push(memory.text);
        }
    }

    left_out.add(unchecked, "memory", "memories", UNCHECKED);
    left_out.add(others, "memory", "memories", "it has from others in the space");

    // Anyone in the space may have written the profile...
    let mut own = own_sites::of(&spaces::member_ids(nano.space_id).await?);
    // Also one only this computer can open, because the rest of it names something here...
    own.extend(Site::of(&laravel::config().app.url));

    task::spawn_blocking(move || {
        let _turn = turn;

        file.clean(&own).map(|cleaned| {
            let files = cleaned
                .nano
                .skills
                .iter()
                .filter(|skill| !skill.files_left_out.is_empty());

            left_out.0.extend(files.map(|skill| {
                format!(
                    "The files of the skill “{}”. Only their names go along: {}.",
                    skill.name,
                    // All of them, because they go in...
                    skill.files_left_out.join(", ")
                )
            }));

            Offer {
                cleaned,
                left_out: left_out.0,
            }
        })
    })
    .await
    .map_err(Into::into)
}

const UNCHECKED: &str = "you haven’t checked yet";

/// What stays here, in words.
#[derive(Default)]
struct LeftOut(Vec<String>);

impl LeftOut {
    fn add(&mut self, count: usize, one: &str, many: &str, which: &str) {
        if count > 0 {
            let what = if count == 1 { one } else { many };

            self.0.push(format!("{count} {what} that {which}."));
        }
    }
}

/// A name that every computer takes.
fn file_name(nano: &str) -> String {
    let name: String = nano
        .chars()
        .map(|letter| if letter.is_alphanumeric() { letter } else { '-' })
        .collect();
    let name = name.trim_matches('-');

    format!("{}.nano.json", if name.is_empty() { "nano" } else { name })
}
