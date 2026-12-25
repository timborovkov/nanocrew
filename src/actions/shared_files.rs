//! Files that nanos give each other. They're copied out of one computer when they're given, and into the
//! other when its nano next reads something there, so nothing is ever mounted and any place works.
//!
//! What goes along with a request or an answer is an `Upload` of the run that brings it. What a group got,
//! and what waits for an answer to be finished, is a `SharedFile`.

use std::collections::{HashMap, HashSet};

use laravel::db::{self, FromRow, Json};
use laravel::model::{create, update};
use laravel::time::SignedDuration;

use crate::actions::marks::Mark;
use crate::actions::places;
use crate::actions::uploads::{self, Kept, Sent};
use crate::actions::{deliveries, groups};
use crate::models::{
    ChatId, Exchange, ExchangeStatus, GroupMessage, Nano, Run, RunStatus, SharedFile, Trigger, Upload,
};
use crate::services::feed::Feed;
use crate::services::hidden;
use crate::services::sandbox::{Sandbox, plain_path};

/// How many files go along with one request or answer, and how many a nano gives a group for one request.
pub const MAX_FILES: usize = 10;

/// How large they may be together. One can be as large as whatever a nano can save.
pub const MAX_TOGETHER: u64 = 100 * 1024 * 1024;

/// How much others may have given one nano or group and is still kept here.
const MAX_KEPT: u64 = 1024 * 1024 * 1024;

/// How much of that stays for good. Older files go, but not while a nano still has to read them.
const STAYS: u64 = 500 * 1024 * 1024;

/// How many days a group's file waits for nanos that haven't had a turn there since it was given.
const WAITS_FOR_DAYS: i64 = 7;

const MAX_SENDER_CHARS: usize = 40;

/// Files out of a nano's computer that nobody has yet.
pub struct Copies(Vec<Copy>);

struct Copy {
    /// Where the nano had it.
    source: String,
    kept: Kept,
}

impl Copies {
    pub fn none() -> Self {
        Self(Vec::new())
    }

    /// Remove them, because they couldn't be given.
    pub async fn discard(&self) {
        for copy in &self.0 {
            uploads::discard(std::slice::from_ref(&copy.kept)).await;
        }
    }

    fn bytes(&self) -> u64 {
        self.0.iter().map(|copy| copy.kept.size).sum()
    }

    /// Look again whether there's room, in the transaction that saves them. Others may have been faster.
    fn fit(&self, shelf: &Shelf) -> laravel::Result<()> {
        shelf.has_room(self.bytes())
    }
}

/// Where files go, and what's there already.
struct Shelf {
    folder: String,
    /// What this nano or group already has from others, in bytes.
    kept: u64,
    /// What to say when there's no room.
    full: String,
}

impl Shelf {
    fn has_room(&self, bytes: u64) -> laravel::Result<()> {
        if self.kept + bytes > MAX_KEPT {
            return Err(laravel::abort_with(422, self.full.clone()));
        }

        Ok(())
    }

    async fn of_nano(nano: &Nano) -> laravel::Result<Self> {
        let folder = uploads::folder(nano.id);
        let read: Vec<u64> = Upload::query()
            .filter(Upload::nano_id.eq(nano.id))
            .filter(Upload::folder.is_not_null())
            .filter(Upload::path.ne(""))
            .pluck(Upload::size)
            .await?;

        Ok(Self {
            kept: read.iter().sum::<u64>() + given_to(&folder).await?,
            folder,
            full: format!(
                "{} has no room for more files now. Older ones are cleared every hour. Write what matters instead.",
                nano.name
            ),
        })
    }

    async fn of_group(group_id: u64) -> laravel::Result<Self> {
        let folder = uploads::group_folder(group_id);

        Ok(Self {
            kept: given_to(&folder).await?,
            folder,
            full: format!(
                "This group has no room for more files now: it keeps up to {} GB. Older ones are cleared every hour, \
                 once every nano here has had a turn since, or after {WAITS_FOR_DAYS} days. A message from your owner \
                 to the whole group gives everyone a turn. Until then, write what matters instead.",
                MAX_KEPT >> 30
            ),
        })
    }
}

/// How much is in one folder that isn't an upload, in bytes.
async fn given_to(folder: &str) -> laravel::Result<u64> {
    let start = format!("{folder}/");
    let bytes = db::query!("SELECT COALESCE(SUM(size), 0) FROM shared_files WHERE instr(path, {start}) = 1")
        .scalar::<u64>()
        .await?;

    Ok(bytes.unwrap_or_default())
}

/// Copy files to send along with a request to another nano.
pub async fn copy_for(asked: &Nano, giver: &Nano, paths: &[String]) -> laravel::Result<Copies> {
    if paths.is_empty() {
        return Ok(Copies::none());
    }

    copy(giver, paths, &Shelf::of_nano(asked).await?).await
}

/// Copy files out of a nano's computer, all or none.
async fn copy(giver: &Nano, paths: &[String], shelf: &Shelf) -> laravel::Result<Copies> {
    let mut sources: Vec<String> = Vec::new();

    for path in paths {
        let source = plain_path(path)?;

        if !sources.contains(&source) {
            sources.push(source);
        }
    }

    if sources.len() > MAX_FILES {
        return Err(too_many());
    }

    let sandbox = laravel::resolve::<Sandbox>().await?;
    let mut copies = Copies::none();

    for source in sources {
        let copied = async {
            let bytes = sandbox
                .copy_file(&giver.sandbox, &source)
                .await
                .map_err(places::told_in_chat)?;
            let size = copies.bytes() + bytes.len() as u64;

            if size > MAX_TOGETHER {
                return Err(laravel::abort_with(
                    413,
                    format!(
                        "These files are more than {} MB together. Give fewer, or pack them smaller.",
                        MAX_TOGETHER >> 20
                    ),
                ));
            }

            shelf.has_room(size)?;

            uploads::keep_in(&shelf.folder, &safe_name(&source), bytes).await
        };

        match copied.await {
            Ok(kept) => copies.0.push(Copy { source, kept }),
            Err(error) => {
                copies.discard().await;
                return Err(error);
            }
        }
    }

    Ok(copies)
}

/// Give files to a run that another nano set off. Call it in the transaction that adds the run.
pub async fn attach(nano: &Nano, run: &Run, giver: &str, copies: &Copies) -> laravel::Result<()> {
    if copies.0.is_empty() {
        return Ok(());
    }

    copies.fit(&Shelf::of_nano(nano).await?)?;

    let folder = new_folder(giver);
    let mut names = Names::default();

    for Copy { kept, .. } in &copies.0 {
        create!(Upload {
            nano: nano,
            run: run,
            name: names.unused(&kept.name),
            media_type: &kept.media_type,
            size: kept.size,
            path: &kept.path,
            folder: Some(folder.clone()),
        })
        .await?;
    }

    Ok(())
}

/// Who gets what a nano gives, and what it's told about that.
pub struct Given {
    pub names: Vec<String>,
    /// The nano that gets them, unless it's a group.
    pub to: Option<String>,
    pub note: &'static str,
}

/// Give files to whoever a nano works for in this run: the nano that asked, or the group. `nano` is loaded
/// for the chat the run is in.
pub async fn give(nano: &Nano, run: &Run, paths: &[String], message: Option<&str>) -> laravel::Result<Given> {
    if paths.is_empty() {
        return Err(laravel::abort_with(422, "Name at least one file."));
    }

    if let Some(group_id) = run.group_id {
        return give_to_group(nano, run.id, group_id, paths, message).await;
    }

    let exchange = match run.exchange_id {
        Some(id) => Exchange::find(id).await?,
        None => None,
    };
    let asker = match exchange.as_ref().and_then(|exchange| exchange.asker_id) {
        Some(id) => Nano::find(id).await?,
        None => None,
    };

    match (exchange, asker) {
        (Some(exchange), Some(asker)) => give_with_answer(nano, run.id, &exchange, &asker, paths).await,
        (Some(_), None) => Err(laravel::abort_with(410, "The nano that asked isn't there any more.")),
        (None, _) => Err(laravel::abort_with(422, "Nobody here can get files from you.")),
    }
}

async fn give_with_answer(
    nano: &Nano,
    run_id: u64,
    exchange: &Exchange,
    asker: &Nano,
    paths: &[String],
) -> laravel::Result<Given> {
    let copies = copy(nano, paths, &Shelf::of_nano(asker).await?).await?;

    let saved = db::transaction(async |_tx| {
        still_running(run_id).await?;

        // What it asked may have ended meanwhile, with nobody left to read the answer...
        if Exchange::find_or_fail(exchange.id).await?.status != ExchangeStatus::Open {
            return Err(laravel::abort_with(410, "Nobody waits for this answer any more."));
        }

        let mut before = of_answer(exchange.id).await?;
        let sources: HashSet<&str> = copies.0.iter().map(|copy| copy.source.as_str()).collect();

        // Giving one again brings it up to date...
        for old in before.extract_if(.., |file| sources.contains(file.source.as_str())) {
            old.delete().await?;
        }

        if before.len() + copies.0.len() > MAX_FILES {
            return Err(too_many());
        }

        let bytes: u64 = before.iter().map(|file| file.size).sum();

        if bytes + copies.bytes() > MAX_TOGETHER {
            return Err(laravel::abort_with(
                413,
                format!(
                    "With the ones before, that's more than {} MB for one answer.",
                    MAX_TOGETHER >> 20
                ),
            ));
        }

        copies.fit(&Shelf::of_nano(asker).await?)?;

        let folder = before
            .first()
            .map_or_else(|| new_folder(&nano.name), |file| file.folder.clone());
        let mut names = Names(before.into_iter().map(|file| file.name).collect());

        save(&copies, &folder, &mut names, run_id, Some(exchange.id), None).await
    })
    .await;

    if saved.is_err() {
        copies.discard().await;
    }

    Ok(Given {
        names: saved?,
        to: Some(asker.name.clone()),
        note: "They go along with your answer, once you're done.",
    })
}

async fn give_to_group(
    nano: &Nano,
    run_id: u64,
    group_id: u64,
    paths: &[String],
    message: Option<&str>,
) -> laravel::Result<Given> {
    let mut copies = copy(nano, paths, &Shelf::of_group(group_id).await?).await?;
    let again = given_before(&Run::find_or_fail(run_id).await?, &copies).await?;

    // After a restart it may not know that it did...
    for copy in copies.0.extract_if(.., |copy| again.contains(&copy.source)) {
        uploads::discard(std::slice::from_ref(&copy.kept)).await;
    }

    if copies.0.is_empty() {
        return Ok(Given {
            names: Vec::new(),
            to: None,
            note: "The group already has these from you, just as they are.",
        });
    }

    let saved = db::transaction(async |_tx| {
        let run = still_running(run_id).await?;

        if groups::present(nano, ChatId::Group(group_id)).await?.is_none() {
            return Err(laravel::abort_with(410, "You aren't in this group any more."));
        }

        // Counted here, where no other call can come in between...
        let before = given_for(&run).await?;
        let bytes: u64 = before.iter().map(|file| file.size).sum();

        if before.len() + copies.0.len() > MAX_FILES || bytes + copies.bytes() > MAX_TOGETHER {
            return Err(laravel::abort_with(
                422,
                format!(
                    "For one request, you can give a group at most {MAX_FILES} files and {} MB together. You gave {} so \
                     far, with {} MB. Pack the rest into one file if it fits, or leave it for the next request.",
                    MAX_TOGETHER >> 20,
                    before.len(),
                    bytes.div_ceil(1 << 20)
                ),
            ));
        }

        copies.fit(&Shelf::of_group(group_id).await?)?;

        let mut names = Names::default();
        let folder = new_folder(&nano.name);
        let mark = Mark::of(nano, &run).await?.and_since(laravel::now().timestamp());
        let text = match message.map(str::trim).filter(|text| !text.is_empty()) {
            Some(text) => text.to_owned(),
            None => {
                let mut names = Names::default();
                let names: Vec<String> = copies.0.iter().map(|copy| names.unused(&copy.kept.name)).collect();

                listed(names.iter().map(String::as_str))
            }
        };
        let message = create!(GroupMessage {
            group_id: group_id,
            user_id: Some(run.user_id),
            nano_id: Some(nano.id),
            run_id: Some(run.id),
            author: Some(nano.name.clone()),
            text: text,
            recipients: Vec::<u64>::new(),
            mark: Some(Json(mark)),
        })
        .await?;

        save(&copies, &folder, &mut names, run_id, None, Some(message.id)).await
    })
    .await;

    if saved.is_err() {
        copies.discard().await;
    }

    let names = saved?;
    laravel::resolve::<Feed>().await?.changed(nano);

    Ok(Given {
        names,
        to: None,
        note: "Everyone in the group has them now, so your reply needn't list them.",
    })
}

/// What stands for files in a group that came without a message.
pub fn listed<'a>(names: impl Iterator<Item = &'a str>) -> String {
    names.collect::<Vec<_>>().join(", ")
}

/// What a nano gave its group so far for the request that a run belongs to. Each report of a subagent is a run of
/// its own, so starting some doesn't get around the limit.
async fn given_for(run: &Run) -> laravel::Result<Vec<SharedFile>> {
    let mut run_ids = vec![run.id];

    if !run.chain.is_empty() {
        run_ids = Run::query()
            .filter(Run::nano_id.eq(run.nano_id))
            .filter(Run::chain.eq(run.chain.clone()))
            .filter(Run::group_id.eq(run.group_id))
            .pluck(Run::id)
            .await?;
    }

    SharedFile::query()
        .filter(SharedFile::run_id.is_in(run_ids))
        .filter(SharedFile::group_message_id.is_not_null())
        .order_by(SharedFile::id.asc())
        .get()
        .await
}

/// Which nano gave the files of these messages in a group, and for which request, by run.
pub async fn requests_of(messages: Vec<u64>) -> laravel::Result<HashMap<u64, (u64, String)>> {
    let files = of_messages(messages).await?;
    let ids: Vec<u64> = files.iter().filter_map(|file| file.run_id).collect();
    let runs = Run::query().filter(Run::id.is_in(ids)).get().await?;

    Ok(runs
        .into_iter()
        .map(|run| {
            let chain = if run.chain.is_empty() {
                run.id.to_string()
            } else {
                run.chain
            };

            (run.id, (run.nano_id, chain))
        })
        .collect())
}

/// Which of these a nano already gave the group as they are, for this request.
async fn given_before(run: &Run, copies: &Copies) -> laravel::Result<HashSet<String>> {
    let mut latest: HashMap<String, SharedFile> = HashMap::new();

    for file in given_for(run).await? {
        latest.insert(file.source.clone(), file);
    }

    let mut same = HashSet::new();

    for Copy { source, kept } in &copies.0 {
        let Some(file) = latest
            .get(source)
            .filter(|file| file.size == kept.size && !file.path.is_empty())
        else {
            continue;
        };

        if uploads::is_same(&file.path, &kept.path, kept.size).await? {
            same.insert(source.clone());
        }
    }

    Ok(same)
}

async fn save(
    copies: &Copies,
    folder: &str,
    names: &mut Names,
    run_id: u64,
    exchange_id: Option<u64>,
    group_message_id: Option<u64>,
) -> laravel::Result<Vec<String>> {
    let mut given = Vec::with_capacity(copies.0.len());

    for Copy { source, kept } in &copies.0 {
        let name = names.unused(&kept.name);

        create!(SharedFile {
            exchange_id: exchange_id,
            group_message_id: group_message_id,
            run_id: Some(run_id),
            source: source,
            folder: folder,
            name: &name,
            media_type: &kept.media_type,
            size: kept.size,
            path: &kept.path,
        })
        .await?;
        given.push(name);
    }

    Ok(given)
}

/// The run as it is now, unless its owner stopped it.
pub async fn still_running(run_id: u64) -> laravel::Result<Run> {
    Run::find(run_id)
        .await?
        .filter(|run| run.status == RunStatus::Running && !run.stopping)
        .ok_or_else(|| laravel::abort_with(409, "Your owner stopped this."))
}

/// What a nano wants to give back with its answer.
pub async fn of_answer(exchange_id: u64) -> laravel::Result<Vec<SharedFile>> {
    SharedFile::query()
        .filter(SharedFile::exchange_id.eq(exchange_id))
        .order_by(SharedFile::id.asc())
        .get()
        .await
}

/// Hand over the files that go with an answer. Call it in the transaction that adds the run which brings it.
pub async fn bring_with_answer(exchange_id: u64, asker: &Nano, run: &Run) -> laravel::Result<()> {
    for file in of_answer(exchange_id).await? {
        create!(Upload {
            nano: asker,
            run: run,
            name: &file.name,
            media_type: &file.media_type,
            size: file.size,
            path: &file.path,
            folder: Some(file.folder.clone()),
        })
        .await?;
        file.delete().await?;
    }

    Ok(())
}

/// What nanos gave with these messages in a group.
pub async fn of_messages(ids: Vec<u64>) -> laravel::Result<Vec<SharedFile>> {
    SharedFile::query()
        .filter(SharedFile::group_message_id.is_in(ids))
        .order_by(SharedFile::id.asc())
        .get()
        .await
}

/// The same, as a chat shows them, by message.
pub async fn shown_with(group_id: u64, messages: Vec<u64>) -> laravel::Result<HashMap<u64, Vec<Sent>>> {
    let mut shown: HashMap<u64, Vec<Sent>> = HashMap::new();

    for file in of_messages(messages).await? {
        let sent = Sent {
            id: file.id,
            size: file.size,
            image: file.is_image(),
            href: (!file.path.is_empty()).then(|| format!("/groups/{group_id}/files/{}", file.id)),
            name: file.name,
        };
        shown
            .entry(file.group_message_id.unwrap_or_default())
            .or_default()
            .push(sent);
    }

    Ok(shown)
}

/// What went back and forth with requests, and which way.
#[derive(Default)]
pub struct Exchanged(HashMap<(u64, Trigger), Vec<Sent>>);

impl Exchanged {
    pub async fn load(exchanges: &[Exchange]) -> laravel::Result<Self> {
        let nanos: HashSet<u64> = exchanges
            .iter()
            .flat_map(|exchange| [exchange.asker_id, exchange.asked_id])
            .flatten()
            .collect();
        let oldest = exchanges.iter().map(|exchange| exchange.created_at).min();
        let Some(oldest) = oldest else {
            return Ok(Self::default());
        };
        let files = Upload::query()
            .filter(Upload::nano_id.is_in(nanos.into_iter().collect::<Vec<_>>()))
            .filter(Upload::folder.is_not_null())
            .filter(Upload::created_at.ge(oldest))
            .order_by(Upload::id.asc())
            .get()
            .await?;
        let run_ids: Vec<u64> = files.iter().map(|file| file.run_id).collect();
        let runs = Run::query().filter(Run::id.is_in(run_ids)).get().await?;
        let brought: HashMap<u64, (u64, Trigger)> = runs
            .into_iter()
            .filter_map(|run| {
                let exchange = match run.trigger {
                    Trigger::Answer => run.answer_to,
                    _ => run.exchange_id,
                };

                Some((run.id, (exchange?, run.trigger)))
            })
            .collect();
        let mut found = Self::default();

        for file in &files {
            if let Some(way) = brought.get(&file.run_id) {
                found.0.entry(*way).or_default().push(Sent::from(file));
            }
        }

        Ok(found)
    }

    pub fn take(&mut self, exchange_id: u64, trigger: Trigger) -> Vec<Sent> {
        self.0.remove(&(exchange_id, trigger)).unwrap_or_default()
    }
}

/// Forget what was meant for answers that will never come.
pub async fn forget_unsent() -> laravel::Result<()> {
    let open = ExchangeStatus::Open;

    db::query!("DELETE FROM shared_files WHERE exchange_id IN (SELECT id FROM exchanges WHERE status <> {open})")
        .delete()
        .await?;

    Ok(())
}

/// Which nano wrote a message in a group.
#[derive(FromRow)]
struct Giver {
    id: u64,
    nano_id: Option<u64>,
}

/// Stop keeping older files for each nano and group once there are many. Their names stay in the chat, and
/// so does what's on the nanos' computers. The next sweep removes them from the disk.
pub async fn forget_old() -> laravel::Result<()> {
    let nanos = Upload::query()
        .filter(Upload::folder.is_not_null())
        .filter(Upload::path.ne(""));
    let nanos: HashSet<u64> = nanos.pluck(Upload::nano_id).await?.into_iter().collect();

    for nano_id in nanos {
        let files = Upload::query()
            .filter(Upload::nano_id.eq(nano_id))
            .filter(Upload::folder.is_not_null())
            .filter(Upload::path.ne(""))
            .order_by(Upload::id.desc())
            .get()
            .await?;
        let unread: HashSet<u64> = Run::query()
            .filter(Run::nano_id.eq(nano_id))
            .filter(Run::status.is_in([RunStatus::Queued, RunStatus::Running, RunStatus::Waiting]))
            .pluck(Run::id)
            .await?
            .into_iter()
            .collect();

        for mut file in past(files, STAYS, |file| file.size, |file| unread.contains(&file.run_id)) {
            db::transaction(async |_tx| {
                deliveries::forget_image(&file.path).await?;
                update!(file { path: "" }).await
            })
            .await?;
        }
    }

    // There can be more files than a query takes values, so none goes by a list of them...
    let given = SharedFile::query()
        .filter(SharedFile::path.ne(""))
        .select_column(SharedFile::group_message_id);
    let groups = GroupMessage::query().filter(GroupMessage::id.is_in(given));
    let groups: HashSet<u64> = groups.pluck(GroupMessage::group_id).await?.into_iter().collect();

    for group_id in groups {
        let messages = GroupMessage::query().filter(GroupMessage::group_id.eq(group_id));
        let givers: Vec<Giver> = db::table("group_messages")
            .select(["id", "nano_id"])
            .filter(db::col("group_id").eq(group_id))
            .get()
            .await?;
        let givers: HashMap<u64, Option<u64>> = givers.into_iter().map(|giver| (giver.id, giver.nano_id)).collect();
        let files = SharedFile::query()
            .filter(SharedFile::group_message_id.is_in(messages.select_column(GroupMessage::id)))
            .filter(SharedFile::path.ne(""))
            .order_by(SharedFile::id.desc())
            .get()
            .await?;
        let readers = groups::readers(group_id).await?;
        let waits_since = laravel::now().timestamp() - SignedDuration::from_hours(WAITS_FOR_DAYS * 24);
        // Whoever came later may still read it, but nothing waits for them...
        let is_unread = |file: &SharedFile| {
            let message_id = file.group_message_id.unwrap_or_default();
            let giver = givers.get(&message_id).copied().flatten();

            file.created_at > waits_since
                && readers.iter().any(|reader| {
                    giver != Some(reader.nano_id) && reader.since <= file.created_at && reader.read < message_id
                })
        };

        for mut file in past(files, STAYS, |file| file.size, is_unread) {
            db::transaction(async |_tx| {
                deliveries::forget_image(&file.path).await?;
                update!(file { path: "" }).await
            })
            .await?;
        }
    }

    Ok(())
}

/// The files that no longer fit, when the first ones stay. Unread ones always do, and take their room first.
fn past<T>(files: Vec<T>, room: u64, size: impl Fn(&T) -> u64, is_unread: impl Fn(&T) -> bool) -> Vec<T> {
    let (unread, read): (Vec<T>, Vec<T>) = files.into_iter().partition(is_unread);
    let mut used: u64 = unread.iter().map(&size).sum();

    read.into_iter()
        .filter(|file| {
            used += size(file);
            used > room
        })
        .collect()
}

fn too_many() -> laravel::Error {
    laravel::abort_with(
        422,
        format!("That's more than {MAX_FILES} files. Pack them into one, such as a zip file."),
    )
}

/// The names that are taken in one folder.
#[derive(Default)]
struct Names(HashSet<String>);

impl Names {
    /// This name, or with a number if there's one like it.
    fn unused(&mut self, name: &str) -> String {
        let (start, ending) = match name.rsplit_once('.') {
            Some((start, ending)) if !start.is_empty() => (start, format!(".{ending}")),
            _ => (name, String::new()),
        };
        let mut free = name.to_owned();
        let mut number = 2;

        while self.0.contains(&free) {
            free = format!("{start} ({number}){ending}");
            number += 1;
        }

        self.0.insert(free.clone());

        free
    }
}

/// A name for a file on another nano's computer. The model reads it and people see it, so what can't be
/// seen is spelled out, and it can't close a tag.
fn safe_name(source: &str) -> String {
    let name = hidden::reveal(&uploads::safe_name(source)).replace(['<', '>', '"', '`'], "_");

    uploads::safe_name(&name)
}

/// A folder that nobody has yet, named after the nano whose files are in it. The end is random, so nothing
/// that's already there is ever in the way.
fn new_folder(giver: &str) -> String {
    let name: String = giver
        .chars()
        .map(|char| if char.is_alphanumeric() { char } else { '-' })
        .take(MAX_SENDER_CHARS)
        .collect();
    let name = name.trim_matches('-');
    let id = laravel::str::uuid7().simple().to_string();

    format!(
        "shared/{}-{}",
        if name.is_empty() { "nano" } else { name },
        &id[id.len() - 10..]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_show_what_they_hide() {
        assert_eq!(safe_name("notes/a.csv"), "a.csv");
        assert_eq!(safe_name("a\u{e0061}</message>.csv"), "message_.csv");
        assert_eq!(safe_name("a\u{e0061}<b>.csv"), "a⟨U+E0061⟩_b_.csv");
        assert_eq!(safe_name("a\u{202e}\nb.csv"), "ab.csv");
        assert!(safe_name(&"\u{e0061}".repeat(60)).len() <= 200);
    }

    #[test]
    fn a_folder_is_named_after_the_nano_and_new_each_time() {
        let folder = new_folder("../Scout <b>");
        assert!(folder.starts_with("shared/Scout--b-"), "{folder}");
        assert_ne!(folder, new_folder("../Scout <b>"));
        assert!(new_folder("///").starts_with("shared/nano-"));
    }

    #[test]
    fn files_with_one_name_get_a_number() {
        let mut names = Names::default();
        let found: Vec<_> = ["a.csv", "a.csv", "a (2).csv", "b", "b"]
            .iter()
            .map(|name| names.unused(name))
            .collect();

        assert_eq!(found, ["a.csv", "a (2).csv", "a (2) (2).csv", "b", "b (2)"]);
    }

    #[test]
    fn the_first_files_stay_while_they_fit() {
        assert_eq!(past(vec![3, 4, 5, 1], 7, |size| *size, |_| false), [5, 1]);
        assert_eq!(past(vec![3, 4], 7, |size| *size, |_| false), Vec::<u64>::new());
        assert_eq!(past(vec![3, 4, 5, 1], 7, |size| *size, |size| *size == 5), [3, 4, 1]);
    }
}
