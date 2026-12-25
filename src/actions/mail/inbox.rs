use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use laravel::db::{self, Json, values};
use laravel::model::{create, update};
use laravel::rate_limit::{self, Limit};
use laravel::task;
use laravel::time::{SignedDuration, Timestamp};

use super::mailbox::{self, Named};
use super::{accounts, others, outbox, waiting};
use crate::actions::{messaging, runs, uploads};
use crate::models::{
    IncomingMail, MailAccount, MailCode, MailInbox, Mailbox, MessageRequest, Nano, NanoPolicy, Trigger, User,
};
use crate::services::mail::imap::{Listed, Place};
use crate::services::mail::message::{Attachment, MAX_BYTES, Mail};
use crate::services::mail::room::{Login, Mailroom, Side};
use crate::services::mail::server::Trouble;
use crate::services::mail::verify::{self, Proof, Verdict};
use crate::services::mail::{Dns, Unreachable};

const FINGERPRINTS: &str = "mail_fingerprints";

/// Stands among the fingerprints after a restore, and expires once every mail from before it is too old. It
/// has to outlive the mailbox too.
pub const RESTORED: &str = "restored";

/// How old a mail may be. Someone who got hold of an old one can't use it later.
pub const MAX_AGE: SignedDuration = SignedDuration::from_hours(3 * 24);

/// How many mails a person can send their nanos in an hour.
const PER_HOUR: u32 = 30;

/// How many nanos one mail can go to.
const MAX_NANOS: usize = 5;

/// How many mails that may be from one person wait to be read at most. Anyone can sign one with a key that
/// isn't there, and only a look at the whole mail and at the key shows that.
const MAX_WAITING: u64 = 2000;

/// How many of those one round reads for each person, and how many it may read or ask for a key in vain. The
/// next round goes on.
const MAX_A_ROUND: usize = 100;
const MAX_IN_VAIN: usize = 3;

/// How often a mail is tried. The pauses in between double, so this is about half an hour.
const MAX_ATTEMPTS: u32 = 7;
const FIRST_PAUSE_SECONDS: i64 = 30;

/// How long a mail waits at most for a key that nobody answers for. One that needs the same key as many
/// others may never have a try of its own.
const MAX_KEY_WAIT: SignedDuration = SignedDuration::from_hours(1);

/// How often a key is asked for, for a mail to a nano's inbox.
const MAX_KEY_TRIES: u32 = 3;

/// How many failures make a mail the first to go when there are too many. Below that, it may well be theirs.
const GIVEN_UP_AFTER: u32 = 3;

/// How many batches one round looks through before it handles what's there.
const MAX_BATCHES: usize = 20;

/// How long to remember a mail that's done, for an answer that comes late.
const REMEMBERED: SignedDuration = SignedDuration::from_hours(30 * 24);

const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;
const MAX_FILES: usize = 10;

/// A picture within the text below this is a logo or a line, and not what the mail is about.
const MIN_INLINE_BYTES: usize = 20 * 1024;

/// How long a signature under a mail is at most.
const MAX_SIGNATURE_LINES: usize = 15;

const TOO_LARGE_MAIL: &str = "It’s larger than 25 MB.";
const TOO_OLD: &str = "It’s older than three days. Send it again.";
const NOT_NAMED: &str = "The mailbox isn’t among its recipients. Put it in To or Cc, not in Bcc.";
const NOT_WORKING: &str = "Something went wrong while it was read. Send it again.";
const NO_KEY_NOW: &str = "Its signature couldn’t be checked, because the name servers didn’t answer.";
const BEFORE_RESTORE: &str = "It’s from before Nanocrew was restored from a backup, so your nanos may have read it \
    already. Send it again if they haven’t.";
const TOO_MANY: &str = "So many mails came that say they’re from you that some weren’t read. If your nano hasn’t \
    answered one of yours, send it again.";

const IN_DOUBT: &str = "It couldn’t be read safely. Send the code again, without anything else in the mail.";

const NO_NANO: &str = "There’s no nano for this address, so nobody got your mail. You can choose who answers you in \
    the app, under Settings, then Messaging.";
const TOO_MANY_NANOS: &str = "A mail can go to five nanos at most, so nobody got yours.";
const TOO_LARGE_FILE: &str = "Nanos can only take files up to 10 MB, and ten of them, so nobody got your mail.";
const NO_ROOM: &str = "This chat has no room for more files, so your nano didn’t get your mail. All the files in it \
    can be up to 1 GB together.";
const TOO_MANY_WAIT: &str = "Your mail couldn’t be read safely, and too many wait for you in the app already, so \
    nobody got it. Look at those first.";
const SLOW_DOWN: &str = "You’ve sent more than 30 mails within an hour, so your nanos didn’t get this one. Wait a \
    while, or go on in the app.";

const LOOSE_FILE: &str = "doesn’t rule out that spaces in it were changed on the way. In a .zip it would arrive as \
    it was sent.";
const IN_DOUBT_FILE: &str = "doesn’t rule out that it was changed on the way.";

/// Look for new mail and handle it. A tick calls it.
pub async fn read() -> laravel::Result<()> {
    let Some(mailbox) = mailbox::current().await? else {
        return Ok(());
    };

    if mailbox
        .read_after
        .is_some_and(|after| after > laravel::now().timestamp())
    {
        return Ok(());
    }

    let Some(login) = mailbox::login(&mailbox, Side::Incoming).await? else {
        return Ok(());
    };
    let room = laravel::resolve::<Mailroom>().await?;

    match look(&room, &mailbox, &login).await? {
        Ok(()) => mailbox::note(&mailbox, Side::Incoming, None).await?,
        Err(trouble) => {
            return mailbox::note(&mailbox, Side::Incoming, Some(&trouble.to_string())).await;
        }
    }

    handle(&room, &mailbox, &login).await
}

/// Note which new mails may be for us. Nothing changes in the mailbox, and none of what they say is kept.
async fn look(room: &Mailroom, mailbox: &Mailbox, login: &Login) -> laravel::Result<Result<(), Trouble>> {
    let place = match room.look(login).await {
        Ok(place) => place,
        Err(trouble) => return Ok(Err(trouble)),
    };
    let Some(mut read_up_to) = position(mailbox, place).await? else {
        return Ok(Ok(()));
    };

    for _ in 0..MAX_BATCHES {
        if place.newest <= read_up_to {
            break;
        }

        let listed = match room.after(login, read_up_to).await {
            Ok(listed) => listed,
            Err(trouble) => return Ok(Err(trouble)),
        };
        let Some(last) = listed.last().map(|mail| mail.number) else {
            break;
        };

        if !keep(mailbox, place, read_up_to, &listed).await? {
            break;
        }

        read_up_to = last;
    }

    Ok(Ok(()))
}

/// Up to where the mailbox was read. If that's unknown, or its mails have other numbers now, it starts
/// after the newest one: an old mail is never taken for a new one. None if the mailbox changed meanwhile.
async fn position(mailbox: &Mailbox, place: Place) -> laravel::Result<Option<u32>> {
    if mailbox.numbering == Some(place.numbering)
        && let Some(read_up_to) = mailbox.read_up_to
    {
        return Ok(Some(read_up_to));
    }

    db::transaction(async |_tx| {
        if !mailbox::is_current(mailbox).await? {
            return Ok(None);
        }

        IncomingMail::query()
            .filter(IncomingMail::handled.eq(false))
            .delete()
            .await?;
        update!(Mailbox::query().filter(Mailbox::id.eq(mailbox.id)) {
            numbering: Some(place.numbering),
            read_up_to: Some(place.newest),
        })
        .await?;

        Ok(Some(place.newest))
    })
    .await
}

/// Write down the mails to handle together with how far this got, so a crash neither loses one nor
/// brings it twice. Returns false if the mailbox changed meanwhile.
async fn keep(mailbox: &Mailbox, place: Place, after: u32, listed: &[Listed]) -> laravel::Result<bool> {
    db::transaction(async |_tx| {
        let is_expected = mailbox::current().await?.is_some_and(|now| {
            now.id == mailbox.id && now.numbering == Some(place.numbering) && now.read_up_to == Some(after)
        });

        if !is_expected {
            return Ok(false);
        }

        for mail in listed {
            keep_one(mailbox, mail).await?;
        }

        update!(Mailbox::query().filter(Mailbox::id.eq(mailbox.id)) {
            read_up_to: listed.last().map(|mail| mail.number),
        })
        .await?;

        Ok(true)
    })
    .await
}

async fn keep_one(mailbox: &Mailbox, listed: &Listed) -> laravel::Result<()> {
    let Ok(head) = Mail::read([listed.lines.as_slice(), b"\r\n"].concat()) else {
        return Ok(());
    };
    let Some(from) = &head.from else {
        return Ok(());
    };

    // Our own mail, however it came back...
    if accounts::is_ours(mailbox, &from.address) {
        return Ok(());
    }

    let code = accounts::code_in(&head.subject).await?;
    let account = match accounts::by_address(&from.address).await? {
        Some(account) if others::is_stranger(mailbox, &head, &account).await? => None,
        account => account,
    };

    // Everyone else gets no answer. Unless a nano here takes mail from others, it's as if nothing came...
    if account.is_none() && code.is_none() {
        return if listed.size > MAX_BYTES {
            Ok(())
        } else {
            others::expect(mailbox, &head, listed).await
        };
    }

    if listed.size > MAX_BYTES {
        return match (code, account) {
            (Some(code), _) => accounts::refuse(code, TOO_LARGE_MAIL).await,
            (None, Some(account)) => accounts::note(&account, Some(&not_passed_on(TOO_LARGE_MAIL))).await,
            (None, None) => Ok(()),
        };
    }

    // Most of what others send in someone's name ends here, and takes no place from their own mail. Whether a
    // program wrote it hardly matters for a note in the app...
    if listed.has_all_lines()
        && let Some(why) = verify::hopeless(&head)
    {
        return match (code, account) {
            (Some(code), _) => accounts::refuse(code, &why.to_string()).await,
            (None, Some(account)) => accounts::note(&account, Some(&not_passed_on(&why.to_string()))).await,
            (None, None) => Ok(()),
        };
    }

    // A code says more than who it's from: the address may be linked already, and be linked anew...
    let account = account.filter(|_| code.is_none());

    if let Some(account) = &account {
        let waiting = IncomingMail::query()
            .filter(IncomingMail::mail_account_id.eq(Some(account.id)))
            .filter(IncomingMail::handled.eq(false))
            .count()
            .await?;

        if waiting >= MAX_WAITING {
            accounts::note_lost(account, TOO_MANY).await?;

            if !give_one_up(account).await? {
                return Ok(());
            }
        }
    }

    create!(IncomingMail {
        mail_account_id: account.map(|account| account.id),
        mail_code_id: code.map(|code| code.id),
        number: listed.number,
        received_at: listed.received,
    })
    .await?;

    Ok(())
}

/// Make room for a new mail: the one that failed most often is the least likely to be theirs, and of
/// several the last that came. What failed for one that needs the same key counts too, as that was only
/// tried once for all of them. Returns false if none failed often enough.
async fn give_one_up(account: &MailAccount) -> laravel::Result<bool> {
    let failed = IncomingMail::query()
        .filter(IncomingMail::mail_account_id.eq(Some(account.id)))
        .filter(IncomingMail::handled.eq(false))
        .filter(IncomingMail::holds_others.eq(false))
        .filter(IncomingMail::attempts.gt(0_u32))
        .get()
        .await?;
    let mut of_key: HashMap<&str, u32> = HashMap::new();

    for mail in &failed {
        if let Some(key) = &mail.silent_key {
            *of_key.entry(key).or_default() += mail.attempts;
        }
    }

    let failures = |mail: &IncomingMail| {
        let key = mail.silent_key.as_deref().and_then(|key| of_key.get(key));

        key.copied().unwrap_or(mail.attempts)
    };
    let Some(worst) = failed.iter().max_by_key(|mail| (failures(mail), mail.id)) else {
        return Ok(false);
    };

    if failures(worst) < GIVEN_UP_AFTER {
        return Ok(false);
    }

    let Some(key) = &worst.silent_key else {
        return mark(worst).await;
    };
    let last = IncomingMail::query()
        .filter(IncomingMail::mail_account_id.eq(Some(account.id)))
        .filter(IncomingMail::handled.eq(false))
        .filter(IncomingMail::holds_others.eq(false))
        .filter(IncomingMail::silent_key.eq(Some(key.clone())))
        .order_by(IncomingMail::id.desc())
        .first()
        .await?;

    mark(last.as_ref().unwrap_or(worst)).await
}

/// The names of keys, looked up for one round. One that nobody answered for isn't asked about again in it.
struct Lookups<'a> {
    room: &'a Mailroom,
    silent: Mutex<HashSet<String>>,
    in_vain: AtomicUsize,
    /// The last name that a mail needed and nobody answered for.
    missed: Mutex<Option<String>>,
}

impl<'a> Lookups<'a> {
    fn new(room: &'a Mailroom) -> Self {
        Self {
            room,
            silent: Mutex::default(),
            in_vain: AtomicUsize::new(0),
            missed: Mutex::default(),
        }
    }

    fn silent(&self) -> MutexGuard<'_, HashSet<String>> {
        self.silent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The name that the mail before this call missed, if any.
    fn take_missed(&self) -> Option<String> {
        self.missed.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    fn miss(&self, name: &str) {
        *self.missed.lock().unwrap_or_else(PoisonError::into_inner) = Some(name.to_owned());
    }

    /// How many names were asked about without an answer.
    fn in_vain(&self) -> usize {
        self.in_vain.load(Ordering::Relaxed)
    }
}

impl Dns for Lookups<'_> {
    async fn txt(&self, name: &str) -> Result<Vec<String>, Unreachable> {
        if self.silent().contains(name) {
            self.miss(name);

            return Err(Unreachable);
        }

        // Until it's answered, because whoever asks may stop waiting. That says nothing about the name, as
        // others before it may have used up the time...
        self.in_vain.fetch_add(1, Ordering::Relaxed);
        let found = self.room.txt(name).await;

        if found.is_ok() {
            self.in_vain.fetch_sub(1, Ordering::Relaxed);
        } else {
            self.silent().insert(name.to_owned());
            self.miss(name);
        }

        found
    }
}

/// Whose mail it is.
enum Whose {
    Account(MailAccount),
    Code(MailCode),
    /// Anyone's, for a nano's inbox.
    Inbox(MailInbox),
}

/// Handle what's waiting, one mail from each person at a time.
async fn handle(room: &Mailroom, mailbox: &Mailbox, login: &Login) -> laravel::Result<()> {
    let waiting = IncomingMail::query()
        .filter(IncomingMail::handled.eq(false))
        // One that was tried before is less likely to be theirs than a new one...
        .order_by(IncomingMail::holds_others.desc())
        .order_by(IncomingMail::attempts.asc())
        .order_by(IncomingMail::id.asc())
        .get()
        .await?;
    let now = laravel::now().timestamp();
    let whose = |mail: &IncomingMail| (mail.mail_account_id, mail.mail_code_id, mail.mail_inbox_id);
    let is_early = |mail: &IncomingMail| mail.not_before.is_some_and(|after| after > now);
    // What someone sent later waits for what they sent first...
    let held: HashSet<_> = waiting
        .iter()
        .filter(|mail| mail.holds_others && is_early(mail))
        .map(whose)
        .collect();
    let mut queues: HashMap<_, VecDeque<IncomingMail>> = HashMap::new();
    let mut turns = Vec::new();

    for mail in waiting {
        if held.contains(&whose(&mail)) || is_early(&mail) {
            continue;
        }

        let queue = queues.entry(whose(&mail)).or_insert_with(|| {
            turns.push(whose(&mail));
            VecDeque::new()
        });

        if queue.len() < MAX_A_ROUND {
            queue.push_back(mail);
        }
    }

    let names = Lookups::new(room);
    let mut in_vain: HashMap<_, usize> = HashMap::new();

    while !turns.is_empty() {
        let mut next = Vec::with_capacity(turns.len());

        for whose in turns {
            let Some(mail) = queues.get_mut(&whose).and_then(VecDeque::pop_front) else {
                continue;
            };
            let was_in_vain = match take(room, &names, mailbox, login, &mail).await {
                Ok(Took::Done) => false,
                // It may not be theirs at all, so it can't hold up what is...
                Ok(Took::Unclear { was_asked, key }) => {
                    wait_for_key(&mail, key, was_asked).await?;

                    was_asked
                }
                Ok(Took::Unread) => {
                    put_off(&mail, NOT_WORKING, false).await?;

                    // Then it isn't about this mail, and the next round says so in Settings...
                    if room.look(login).await.is_err() {
                        return Ok(());
                    }

                    true
                }
                Ok(Took::Stuck) => {
                    put_off(&mail, NOT_WORKING, true).await?;

                    continue;
                }
                Err(error) => {
                    laravel::report(error);
                    put_off(&mail, NOT_WORKING, false).await?;

                    continue;
                }
            };
            let times = in_vain.entry(whose).or_default();
            *times += usize::from(was_in_vain);

            if *times < MAX_IN_VAIN {
                next.push(whose);
            }
        }

        turns = next;
    }

    Ok(())
}

enum Took {
    Done,
    /// It didn't come out of the mailbox whole, and nobody knows whose it is.
    Unread,
    /// Nobody could say whose it is, so ask again later. If it needs the same keys as one before it in this
    /// round, nobody was asked.
    Unclear {
        was_asked: bool,
        /// The name of the key that nobody answered for.
        key: Option<String>,
    },
    /// It's proven to be theirs, and then something went wrong. What they sent later waits for it.
    Stuck,
}

async fn take(
    room: &Mailroom,
    names: &Lookups<'_>,
    mailbox: &Mailbox,
    login: &Login,
    row: &IncomingMail,
) -> laravel::Result<Took> {
    let Some(whose) = whose(row).await? else {
        return finish(row).await;
    };
    let raw = match room.read(login, row.number).await {
        Ok(Some(raw)) => raw,
        // Someone deleted or moved it before its turn...
        Ok(None) => return finish(row).await,
        // The list can say that it's smaller...
        Err(Trouble::TooLarge) => return refuse(row, &whose, TOO_LARGE_MAIL).await,
        Err(_) => return Ok(Took::Unread),
    };
    let received = row.received_at.unwrap_or(row.created_at);
    let digest = others::digest(&raw);
    let mail = match task::spawn_blocking(move || Mail::read(raw)).await {
        Ok(Ok(mail)) => mail,
        Ok(Err(unreadable)) => return refuse(row, &whose, &unreadable.to_string()).await,
        // One that breaks our own reader would do so again, and hold up what comes after it...
        Err(error) => {
            if !error.is_panic() {
                return Ok(Took::Unread);
            }

            laravel::report(error);

            return refuse(row, &whose, NOT_WORKING).await;
        }
    };
    // The server's clock can be behind, but it was here at the latest when we saw it...
    let received = received.max(row.created_at);
    let asked_before = names.in_vain();
    names.take_missed();
    let verdict = verify::sender(&mail, names, received).await;

    if let Whose::Inbox(inbox) = &whose {
        // Nobody has to wait for a mail that counts for little anyway...
        if matches!(verdict, Verdict::CantTell(_)) && !is_tried_enough(row) {
            return Ok(Took::Unclear {
                was_asked: names.in_vain() > asked_before,
                key: names.take_missed(),
            });
        }

        let received = others::Received {
            mail,
            digest,
            at: received,
        };

        return others::take(row, inbox, received, verdict).await.map(|()| Took::Done);
    }

    let judged = match judge(mailbox, &whose, &mail, verdict) {
        Judged::Counts(proof) | Judged::InDoubt(proof) if is_before_restore(&proof).await? => {
            Judged::Refused(BEFORE_RESTORE.to_owned(), Some(proof))
        }
        judged => judged,
    };

    let is_theirs = matches!(judged, Judged::Counts(_) | Judged::InDoubt(_));
    let took = match judged {
        Judged::Counts(proof) => match whose {
            Whose::Account(account) => pass_on(mailbox, row, &account, mail, &proof, true).await,
            Whose::Code(code) => confirm(mailbox, row, code, &mail, &proof).await,
            Whose::Inbox(_) => finish(row).await,
        },
        Judged::InDoubt(proof) => match whose {
            Whose::Account(account) => pass_on(mailbox, row, &account, mail, &proof, false).await,
            Whose::Code(_) | Whose::Inbox(_) => close(row, &whose, Some(IN_DOUBT), Some(&proof)).await,
        },
        Judged::Ignored(proof) => close(row, &whose, None, proof.as_deref()).await,
        Judged::Refused(why, proof) => close(row, &whose, Some(&why), proof.as_deref()).await,
        Judged::Unclear => Ok(Took::Unclear {
            was_asked: names.in_vain() > asked_before,
            key: names.take_missed(),
        }),
    };

    match took {
        Err(error) if is_theirs => {
            laravel::report(error);

            Ok(Took::Stuck)
        }
        took => took,
    }
}

/// Whether a mail to an inbox waited for a key as long as it's worth. It's kept then without its sender being
/// proven.
fn is_tried_enough(row: &IncomingMail) -> bool {
    row.attempts >= MAX_KEY_TRIES || row.created_at < laravel::now().timestamp() - MAX_KEY_WAIT / 2
}

/// None if they unlinked it, or got another code, since it came.
async fn whose(row: &IncomingMail) -> laravel::Result<Option<Whose>> {
    if let Some(id) = row.mail_code_id {
        let code = MailCode::find(id).await?;

        return Ok(code.filter(|code| code.address.is_none()).map(Whose::Code));
    }

    if let Some(id) = row.mail_inbox_id {
        return Ok(MailInbox::find(id).await?.map(Whose::Inbox));
    }

    match row.mail_account_id {
        Some(id) => Ok(MailAccount::find(id).await?.map(Whose::Account)),
        None => Ok(None),
    }
}

/// What to do with a mail.
enum Judged {
    /// It's proven to be from who it says, and a person sent it to us.
    Counts(Box<Proof>),
    /// The same, but nobody can say what exactly it said. So its sender has to look at it first.
    InDoubt(Box<Proof>),
    /// Nobody needs to hear about it.
    Ignored(Option<Box<Proof>>),
    /// With what was still proven of it. Whoever has it could change what isn't, so that it counts, and
    /// send it again. So it's remembered.
    Refused(String, Option<Box<Proof>>),
    /// Ask again later.
    Unclear,
}

/// Decide about a mail. Only `Verified` ever lets one count.
fn judge(mailbox: &Mailbox, whose: &Whose, mail: &Mail, verdict: Verdict) -> Judged {
    let is_from_person = mail.unproven.kind.may_be_answered();
    let (proof, is_certain) = match verdict {
        Verdict::Verified(proof) => (Box::new(proof), true),
        Verdict::TextInDoubt(_, proof) => (proof, false),
        Verdict::CantTell(_) => return Judged::Unclear,
        Verdict::NotVerified(why, proof) if is_from_person => return Judged::Refused(why.to_string(), proof),
        Verdict::NotVerified(_, proof) => return Judged::Ignored(proof),
    };
    let Some(from) = &mail.from else {
        return Judged::Ignored(Some(proof));
    };
    let is_theirs = match whose {
        Whose::Account(account) => account.address == from.address,
        Whose::Code(_) | Whose::Inbox(_) => true,
    };

    // An answer to a program's could be answered by itself, and so on...
    if !is_theirs || !is_from_person || accounts::is_ours(mailbox, &from.address) {
        return Judged::Ignored(Some(proof));
    }

    if laravel::now().timestamp().duration_since(proof.made_at) > MAX_AGE {
        return Judged::Refused(TOO_OLD.to_owned(), Some(proof));
    }

    if mailbox::named_in(mailbox, mail).is_empty() {
        return Judged::Refused(NOT_NAMED.to_owned(), Some(proof));
    }

    if is_certain {
        Judged::Counts(proof)
    } else {
        Judged::InDoubt(proof)
    }
}

/// Whether a mail is from before the last restore. What was read since that backup isn't known any more, and
/// someone who has such a mail could send it again.
pub(super) async fn is_before_restore(proof: &Proof) -> laravel::Result<bool> {
    let too_old_at = proof.made_at.checked_add(MAX_AGE).unwrap_or(Timestamp::MAX);

    db::table(FINGERPRINTS)
        .filter(db::col("fingerprint").eq(RESTORED))
        .filter(db::col("expires_at").ge(too_old_at))
        .exists()
        .await
}

async fn is_known(proof: &Proof) -> laravel::Result<bool> {
    db::table(FINGERPRINTS)
        .filter(db::col("fingerprint").is_in(proof.fingerprints.iter().map(String::as_str)))
        .exists()
        .await
}

/// Remember a mail that's proven. Returns false if it came before. It belongs in the transaction that acts
/// on it, so each counts once.
async fn remember(proof: &Proof) -> laravel::Result<bool> {
    let is_known = is_known(proof).await?;

    // Its date may be ahead, so it's from then that it gets too old...
    let now = laravel::now().timestamp();
    let expires_at = proof
        .latest_at
        .max(now)
        .checked_add(MAX_AGE + SignedDuration::from_hours(1))
        .unwrap_or(Timestamp::MAX);

    for fingerprint in proof.fingerprints.iter().chain([&proof.without_recipients]) {
        db::table(FINGERPRINTS)
            .insert_or_ignore(values! { fingerprint: fingerprint.as_str(), expires_at: expires_at })
            .await?;
    }

    Ok(!is_known)
}

/// Mark a mail as handled. It belongs in the transaction that acts on it. Returns false if it was, or if
/// it's gone because someone unlinked their address.
pub(super) async fn mark(row: &IncomingMail) -> laravel::Result<bool> {
    let marked = IncomingMail::query()
        .filter(IncomingMail::id.eq(row.id))
        .filter(IncomingMail::handled.eq(false))
        .update()
        .handled(true)
        .await?;

    Ok(marked > 0)
}

async fn finish(row: &IncomingMail) -> laravel::Result<Took> {
    mark(row).await?;

    Ok(Took::Done)
}

/// Say in the app why a mail wasn't passed on. Never by mail, because it may not be from them.
async fn refuse(row: &IncomingMail, whose: &Whose, why: &str) -> laravel::Result<Took> {
    close(row, whose, Some(why), None).await
}

/// Be done with a mail that nobody gets, and know it if it comes back.
async fn close(row: &IncomingMail, whose: &Whose, why: Option<&str>, proof: Option<&Proof>) -> laravel::Result<Took> {
    db::transaction(async |_tx| {
        if !mark(row).await? {
            return Ok(Took::Done);
        }

        // One that came before was dealt with then...
        let is_new = match proof {
            Some(proof) => remember(proof).await?,
            None => true,
        };

        match (whose, why.filter(|_| is_new)) {
            (_, None) | (Whose::Inbox(_), _) => {}
            (Whose::Account(account), Some(why)) if proof.is_some() => accounts::note_lost(account, why).await?,
            (Whose::Account(account), Some(why)) => accounts::note(account, Some(&not_passed_on(why))).await?,
            (Whose::Code(code), Some(why)) => accounts::refuse(code.clone(), why).await?,
        }

        Ok(Took::Done)
    })
    .await
}

fn not_passed_on(why: &str) -> String {
    format!("The last mail that says it’s from you wasn’t passed on. {why}")
}

/// Try again later, or give up after a few times.
async fn put_off(row: &IncomingMail, why: &'static str, holds_others: bool) -> laravel::Result<()> {
    if row.attempts + 1 >= MAX_ATTEMPTS {
        return give_up(row, why).await;
    }

    update!(IncomingMail::query().filter(IncomingMail::id.eq(row.id)) {
        attempts: row.attempts + 1,
        holds_others: holds_others,
        silent_key: None::<String>,
        not_before: Some(laravel::now().timestamp() + SignedDuration::from_secs(FIRST_PAUSE_SECONDS << row.attempts)),
    })
    .await?;

    Ok(())
}

/// Try again later, because nobody answered for the key it needs. If that was asked for another mail, it's no
/// failure of this one.
async fn wait_for_key(row: &IncomingMail, key: Option<String>, was_asked: bool) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let was_put_off = row.not_before.is_some();
    let attempts = row.attempts + u32::from(was_asked);

    if attempts >= MAX_ATTEMPTS || (was_put_off && row.created_at < now - MAX_KEY_WAIT) {
        return give_up(row, NO_KEY_NOW).await;
    }

    update!(IncomingMail::query().filter(IncomingMail::id.eq(row.id)) {
        attempts: attempts,
        holds_others: false,
        silent_key: key,
        not_before: Some(now + SignedDuration::from_secs(FIRST_PAUSE_SECONDS << row.attempts)),
    })
    .await?;

    Ok(())
}

async fn give_up(row: &IncomingMail, why: &'static str) -> laravel::Result<()> {
    match whose(row).await? {
        Some(whose) => refuse(row, &whose, why).await.map(drop),
        None => mark(row).await.map(drop),
    }
}

/// Send the second code to whoever proved that the first came from them.
async fn confirm(
    mailbox: &Mailbox,
    row: &IncomingMail,
    code: MailCode,
    mail: &Mail,
    proof: &Proof,
) -> laravel::Result<Took> {
    let Some(from) = &mail.from else {
        return finish(row).await;
    };

    db::transaction(async |_tx| {
        if mark(row).await? && remember(proof).await? && code.expires_at > laravel::now().timestamp() {
            // A mail server may not take other letters in the first part, and then nothing arrives...
            if from.address.is_ascii() {
                accounts::confirm(code, mailbox, &from.address).await?;
            } else {
                accounts::refuse(code, "Addresses with letters like ä before the @ don’t work here.").await?;
            }
        }

        Ok(Took::Done)
    })
    .await
}

/// Hand a mail to the nanos it's for, or keep it for its sender to look at if what it says isn't certain.
/// Their runs and the mark on it are saved together, so neither a restart nor the same mail can start them
/// twice.
async fn pass_on(
    mailbox: &Mailbox,
    row: &IncomingMail,
    account: &MailAccount,
    mail: Mail,
    proof: &Proof,
    is_certain: bool,
) -> laravel::Result<Took> {
    let row = &IncomingMail {
        subject: mail.subject.clone(),
        thread: Some(Json(proof.thread.clone())),
        ..row.clone()
    };

    // Only now, because anyone could use it up otherwise...
    if is_known(proof).await? {
        return finish(row).await;
    }

    if rate_limit::attempt(&format!("mails:{}", account.user_id), Limit::per_hour(PER_HOUR))
        .await?
        .is_err()
    {
        let is_first = rate_limit::attempt(&format!("mails-told:{}", account.user_id), Limit::per_hour(1))
            .await?
            .is_ok();

        return turn_away(mailbox, row, account, proof, is_first.then_some(SLOW_DOWN)).await;
    }

    let named = mailbox::named_in(mailbox, &mail);
    let tagged: Vec<_> = named
        .iter()
        .filter_map(|named| match named {
            Named::Nano(id) => Some(*id),
            _ => None,
        })
        .collect();
    let row = &IncomingMail {
        tagged: Some(Json(tagged.clone())),
        ..row.clone()
    };
    let nanos = match nanos_for(account, &named).await? {
        Ok(nanos) => nanos,
        Err(why) => return turn_away(mailbox, row, account, proof, Some(why)).await,
    };
    let (files, changeable): (Vec<_>, Vec<_>) = mail
        .attachments
        .iter()
        .filter(|file| is_wanted(file))
        .cloned()
        .partition(|file| is_certain && proof.covers(file));

    if !is_certain {
        return hold(
            mailbox,
            row,
            account,
            proof,
            &nanos,
            &words(&mail, proof, &changeable, IN_DOUBT_FILE),
        )
        .await;
    }

    if files.len() > MAX_FILES || files.iter().any(|file| file.size > MAX_FILE_BYTES) {
        return turn_away(mailbox, row, account, proof, Some(TOO_LARGE_FILE)).await;
    }

    let size: u64 = files.iter().map(|file| file.size as u64).sum();

    for nano in &nanos {
        if size > 0 && !uploads::has_room(nano, size).await? {
            return turn_away(mailbox, row, account, proof, Some(NO_ROOM)).await;
        }
    }

    let mut kept = Vec::with_capacity(nanos.len());

    for nano in &nanos {
        match keep_files(nano, &mail, &files).await {
            Ok(files) => kept.push(files),
            Err(error) => {
                for kept in &kept {
                    uploads::discard(kept).await;
                }

                return Err(error);
            }
        }
    }

    let words = words(&mail, proof, &changeable, LOOSE_FILE);
    let saved = db::transaction(async |_tx| {
        if !mark(row).await? {
            return Ok(false);
        }

        if !remember(proof).await? {
            return Ok(false);
        }

        note_thread(row).await?;

        for (nano, kept) in nanos.iter().zip(&kept) {
            save_run(account, row.id, nano, &words, kept).await?;
        }

        accounts::note(account, None).await?;

        Ok(true)
    })
    .await;

    if !matches!(saved, Ok(true)) {
        for kept in &kept {
            uploads::discard(kept).await;
        }
    }

    if saved? {
        for nano in &nanos {
            runs::start(nano).await?;
        }
    }

    Ok(Took::Done)
}

/// Save the run that a mail starts. It belongs in the transaction that marks the mail.
pub(super) async fn save_run(
    account: &MailAccount,
    mail_id: u64,
    nano: &Nano,
    words: &str,
    kept: &[uploads::Kept],
) -> laravel::Result<()> {
    let mut work = runs::Work::new(account, Trigger::Mail, words);
    work.seen.outside = true;
    let run = runs::save(nano, &work, kept).await?;

    create!(MessageRequest {
        run_id: run.id,
        mail_id: Some(mail_id),
    })
    .await?;

    Ok(())
}

/// Keep a mail in the app until its sender looked at it, and tell them so.
async fn hold(
    mailbox: &Mailbox,
    row: &IncomingMail,
    account: &MailAccount,
    proof: &Proof,
    nanos: &[Nano],
    words: &str,
) -> laravel::Result<Took> {
    if !waiting::has_room(account).await? {
        return turn_away(mailbox, row, account, proof, Some(TOO_MANY_WAIT)).await;
    }

    db::transaction(async |_tx| {
        if mark(row).await? && remember(proof).await? {
            note_thread(row).await?;
            waiting::keep(account, row, nanos, proof.latest_at, words).await?;

            let answer = format!(
                "Your mail couldn’t be read safely, because its signature leaves open what exactly it says. So it’s \
                 waiting for you in the app. Look at it there, and pass it on if it’s what you wrote:\n\n<{}>",
                messaging::waiting_address()
            );
            outbox::put_answer(mailbox, account, row, None, &answer).await?;
        }

        Ok(Took::Done)
    })
    .await
}

/// Save what an answer needs.
async fn note_thread(row: &IncomingMail) -> laravel::Result<()> {
    update!(IncomingMail::query().filter(IncomingMail::id.eq(row.id)) {
        subject: row.subject.clone(),
        thread: row.thread.clone(),
        tagged: row.tagged.clone(),
    })
    .await?;

    Ok(())
}

/// Tell someone whose mail is proven why nobody got it, or say nothing.
async fn turn_away(
    mailbox: &Mailbox,
    row: &IncomingMail,
    account: &MailAccount,
    proof: &Proof,
    why: Option<&str>,
) -> laravel::Result<Took> {
    db::transaction(async |_tx| {
        if mark(row).await?
            && remember(proof).await?
            && let Some(why) = why
        {
            note_thread(row).await?;
            outbox::put_answer(mailbox, account, row, None, why).await?;
        }

        Ok(Took::Done)
    })
    .await
}

/// The nanos that a mail is for, if this person may use all of them.
async fn nanos_for(account: &MailAccount, named: &[Named]) -> laravel::Result<Result<Vec<Nano>, &'static str>> {
    let mut nanos: Vec<Nano> = Vec::new();

    if named.len() > MAX_NANOS {
        return Ok(Err(TOO_MANY_NANOS));
    }

    for named in named {
        let id = match named {
            Named::Plain => account.nano_id,
            Named::Nano(id) => Some(*id),
            Named::Nobody => None,
        };
        let nano = match id {
            Some(id) => usable(account, id).await?,
            None => None,
        };

        match nano {
            Some(nano) if nanos.iter().any(|other| other.id == nano.id) => {}
            Some(nano) => nanos.push(nano),
            // The same words as for one that never was...
            None => return Ok(Err(NO_NANO)),
        }
    }

    Ok(Ok(nanos))
}

pub(super) async fn usable(account: &MailAccount, nano_id: u64) -> laravel::Result<Option<Nano>> {
    use laravel::auth::Authorizable;

    let Some(nano) = Nano::find(nano_id).await? else {
        return Ok(None);
    };
    let user = User::find_or_fail(account.user_id).await?;
    let is_allowed = user.can(NanoPolicy::manage, &nano).await?;

    Ok(Some(nano).filter(|nano| is_allowed && nano.archived_at.is_none()))
}

/// Whether a file is more than a part of how the mail looks.
pub(super) fn is_wanted(file: &Attachment) -> bool {
    !file.inline || file.size >= MIN_INLINE_BYTES
}

async fn keep_files(nano: &Nano, mail: &Mail, files: &[Attachment]) -> laravel::Result<Vec<uploads::Kept>> {
    let mut kept = Vec::with_capacity(files.len());

    for file in files {
        match uploads::keep_bytes(nano, &file.name, mail.bytes_of(file)).await {
            Ok(file) => kept.push(file),
            Err(error) => {
                uploads::discard(&kept).await;

                return Err(error);
            }
        }
    }

    Ok(kept)
}

/// What a nano gets to read, which is also what the chat shows. A file that could have changed on the way may do
/// something else than its sender wanted, so it's only named, with why.
fn words(mail: &Mail, proof: &Proof, changeable: &[Attachment], why: &str) -> String {
    let mut text = without_ending(&mail.text, proof.thread.in_reply_to.is_some()).to_owned();

    if mail.is_cut {
        text.push_str("\n\n[The mail goes on, but the rest was too long.]");
    }

    for file in changeable.iter().take(MAX_FILES) {
        text.push_str(&format!(
            "\n\n[The file “{}” was left out, because the mail’s signature {why}]",
            file.name
        ));
    }

    // In an answer it's the one of the mail before...
    if proof.thread.in_reply_to.is_some() || mail.subject.is_empty() {
        text
    } else {
        format!("{}\n\n{text}", mail.subject).trim_end().to_owned()
    }
}

/// A mail's text without its signature, and in an answer also without the mail quoted at its end. A quote is
/// only left out if it has a line above that says when or by whom it was written, because otherwise it may be
/// what the sender is asking about. If nothing else is left, it's all of it.
fn without_ending(text: &str, is_answer: bool) -> &str {
    let text = text.trim();
    let is_quoted = |line: &str| line.starts_with('>');
    let mut end = text;

    if is_answer && is_quoted(last_line(end)) {
        while !end.is_empty() && (is_quoted(last_line(end)) || last_line(end).trim().is_empty()) {
            end = without_last_line(end);
        }

        // Such as "On 4 January, Ada wrote:", in any language, whose address can be in a line of its own...
        let line = last_line(end).trim();

        if line.ends_with(':') && line.contains(|c: char| c.is_ascii_digit() || c == '@') {
            end = without_last_line(end);

            if line.starts_with('<') {
                end = without_last_line(end);
            }
        } else {
            end = text;
        }
    }

    let end = end.trim_end();
    let mark = [end.rfind("\n-- \n"), end.rfind("\n-- \r\n")]
        .into_iter()
        .flatten()
        .max();
    let end = match mark {
        Some(at) if end[at + 1..].lines().count() <= MAX_SIGNATURE_LINES + 1 => end[..at].trim_end(),
        _ => end,
    };

    if end.is_empty() { text } else { end }
}

fn last_line(text: &str) -> &str {
    text.rsplit('\n').next().unwrap_or_default()
}

fn without_last_line(text: &str) -> &str {
    text.rsplit_once('\n').map_or("", |(before, _)| before)
}

/// Forget what can't matter any more: mails that are answered, and those that are too old to count again.
pub async fn sweep() -> laravel::Result<()> {
    let now: Timestamp = laravel::now().timestamp();

    db::table(FINGERPRINTS)
        .filter(db::col("expires_at").lt(now))
        .delete()
        .await?;
    IncomingMail::query()
        .filter(IncomingMail::handled.eq(true))
        .filter(IncomingMail::created_at.lt(now - REMEMBERED))
        .delete()
        .await?;

    others::sweep().await?;
    waiting::sweep().await?;
    accounts::sweep().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_leaves_out_what_it_answers() {
        for ending in [
            "On 4 January, Box wrote:\n> Hi\n> there",
            "On 4 January, Box wrote:\r\n\r\n> Hi\r\n>\r\n\r\n> there\r\n",
            "Le 4 janvier, Box a écrit :\n>> Older\n> Hi",
            "On 4 January at 10:00, Someone With A Long Name\n<box@example.net> wrote:\n> Hi",
            "-- \nAda\nExample",
            "-- \nAda\n\nOn 4 January, Box wrote:\n> Hi",
        ] {
            assert_eq!(
                without_ending(&format!("Yes, do it.\n\n{ending}"), true),
                "Yes, do it.",
                "{ending}"
            );
        }
    }

    #[test]
    fn nothing_someone_wrote_is_left_out() {
        let texts = [
            "Please translate this:\n> Bonjour",
            "Yes.\n> Shall I?",
            "> Shall I?\nYes.",
            "On 4 January, Box wrote:\n> Hi",
            "Do these:\nWash\nOn 4 January, cook:\nRice",
            "One\n--\nTwo",
        ];

        for text in texts {
            assert_eq!(without_ending(text, true), text);
        }

        let quoted = "Is this right?\n\nOn 4 January, Bo wrote:\n> It is";
        assert_eq!(without_ending(quoted, false), quoted);
        let long = format!("One\n-- \n{}", "a line\n".repeat(MAX_SIGNATURE_LINES + 5));
        assert_eq!(without_ending(&long, true), long.trim());
    }
}
