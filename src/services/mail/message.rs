use std::ops::Range;
use std::time::{Duration, Instant};

use laravel::time::Timestamp;
use mail_parser::{Encoding, HeaderForm, Message, MessageParser, MessagePart, PartFlags, PartId};
use serde::{Deserialize, Serialize};
use url::Host;
use url::quirks::domain_to_unicode;

use super::canonical;
use super::layout::{Layout, Versions};
use crate::actions::uploads::safe_name;
use crate::services::page_text;

/// The most a whole mail may have. It's what mail servers commonly take.
pub const MAX_BYTES: usize = 25 * 1024 * 1024;

/// The most its head may have, which is everything before its text. Real ones have a tenth of it.
const MAX_HEAD: usize = 256 * 1024;
const MAX_FIELDS: usize = 1_000;

/// Real mails have a handful of parts, a few levels deep.
const MAX_PARTS: usize = 500;
const MAX_DEPTH: usize = 30;

/// How many addresses, names and the like the lines of all its parts may have together.
const MAX_VALUES: usize = 20_000;

/// How much of its text a nano gets, in bytes.
pub const MAX_TEXT: usize = 100_000;

/// How much of a part is read to find that text, because HTML and spaces can take far more.
pub(super) const MAX_READ: usize = 2 * 1024 * 1024;
pub(super) const READ_HTML_FOR: Duration = Duration::from_secs(20);

const MAX_SUBJECT: usize = 1_000;
const MAX_NAME: usize = 200;
const MAX_RECIPIENTS: usize = 200;
const MAX_REFERENCES: usize = 20;
const MAX_ID: usize = 250;

/// Why something can't be read as a mail at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Unreadable {
    #[error("This mail is larger than 25 MB. Send large files another way.")]
    TooLarge,
    #[error("This mail has far more technical lines at its start than a real one, so it wasn't read.")]
    HeadTooLarge,
    #[error("This mail has far more parts than a real one, so it wasn't read.")]
    TooManyParts,
    #[error("This isn't a mail.")]
    NotMail,
}

/// Who a mail is from or to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailbox {
    /// What the sender wrote beside the address. It can be anything, so it proves nothing, and it's
    /// left out if it looks like another address.
    pub name: Option<String>,
    /// In small letters, and with its domain as DNS has it. So one that only looks like another isn't
    /// equal to it, and shows as `xn--…`.
    pub address: String,
}

impl Mailbox {
    pub fn domain(&self) -> &str {
        self.address.rsplit_once('@').map_or("", |(_, domain)| domain)
    }
}

/// What sort of mail it is, going by what it says about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Nothing says that a program sent it.
    Personal,
    /// A program's own mail or answer, such as an out-of-office note.
    Automatic,
    /// Sent to many, like a newsletter.
    Bulk,
    /// From a mailing list.
    List,
    /// About a mail that couldn't be delivered.
    Bounce,
}

impl Kind {
    /// Answering anything else could go on without end, or reach a whole list.
    pub fn may_be_answered(self) -> bool {
        self == Self::Personal
    }
}

/// A file that came with a mail. `Mail::bytes_of` has what's in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    /// Safe to show and to save under.
    pub name: String,
    /// What the mail says it is, which may not be true.
    pub media_type: String,
    pub size: usize,
    /// Shown within the text, like a picture in a signature.
    pub inline: bool,
    /// Whether it's written down in a way that lets spaces in it change without anyone noticing, see
    /// `Proof::covers`.
    pub(super) has_loose_spaces: bool,
    /// Whether empty lines could be added to it, because nothing says where it ends.
    pub(super) has_open_end: bool,
    part: PartId,
}

/// A mail as it was read. Nothing in it is proven until `verify::sender` says so.
///
/// `Verdict::Verified` then covers `from`, `to`, `cc`, `subject`, `sent_at`, `text`, `is_cut` and the
/// names and types of `attachments`: they're what the sender's domain signed. Only a `Cc` line that the
/// signature leaves out can be missing.
///
/// Most signatures leave spaces out, though. So the text has the sender's words and lines, but someone
/// could have changed how far a line is moved in, or how many spaces there are in a row, unless
/// `Proof::has_exact_spaces`. Tell whoever reads it. In a file that can change what it means, so ask
/// `Proof::covers` before you take what's in one as the sender's.
///
/// It never covers `unproven`. What a mail answers is in `Proof::thread`, and `Reply-To` isn't read at
/// all, so always answer `from`.
#[derive(Debug)]
pub struct Mail {
    /// None if it doesn't name exactly one sender, in a way that every program reads alike.
    pub from: Option<Mailbox>,
    pub to: Vec<Mailbox>,
    pub cc: Vec<Mailbox>,
    /// In one line. It can have hidden characters, as can the text, so show both with `reveal`.
    pub subject: String,
    /// When its sender says they wrote it.
    pub sent_at: Option<Timestamp>,
    /// Exactly what a nano reads, so it's also what the chat must show.
    pub text: String,
    /// There was more text than this.
    pub is_cut: bool,
    pub attachments: Vec<Attachment>,
    pub unproven: Unproven,
    pub(super) head: Head,
    pub(super) layout: Layout,
    /// Whether it reads the same however someone changes the spaces that a relaxed signature lets them.
    /// Only known for one that has a signature.
    pub(super) is_steady: bool,
    message: Message<'static>,
}

/// What a mail says about itself that a signature often leaves out. Anyone who has a verified mail
/// could have changed it, and it's still verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unproven {
    /// Good enough to not answer a mail. That it's `Personal` is no reason to trust it more.
    pub kind: Kind,
    pub thread: Thread,
}

/// Which mail this is, and which it answers. All have their angle brackets and nothing that could
/// break a line, so they can go into the head of a reply as they are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    /// The newest ones, which come last.
    pub references: Vec<String>,
}

impl Mail {
    /// Read a mail from its raw bytes. This can take a moment for a large one, so do it where
    /// nothing else has to wait.
    pub fn read(raw: Vec<u8>) -> Result<Self, Unreadable> {
        if raw.len() > MAX_BYTES {
            return Err(Unreadable::TooLarge);
        }

        let mut mail = Self::read_once(raw)?;

        if mail.head.is_sound && mail.head.count(mail.raw(), "DKIM-Signature") > 0 {
            // If it can't even be read, it doesn't read the same...
            if let Ok(canonical) = Self::read_once(mail.canonical()) {
                mail.is_steady = mail.reads_like(&canonical);
                mail.layout.keep_if_also(&canonical.layout);
            }
        }

        Ok(mail)
    }

    fn read_once(raw: Vec<u8>) -> Result<Self, Unreadable> {
        let mut head = Head::read(&raw)?;
        let message = MessageParser::new()
            .max_depth(MAX_DEPTH)
            .max_parts(MAX_PARTS)
            .max_header_size(MAX_HEAD)
            .max_headers(MAX_FIELDS + MAX_PARTS * 10)
            .max_header_values(MAX_VALUES)
            // One that's packed inside another stays a file, so a mail can't hold more than its size...
            .max_encoded_nesting(0)
            .parse_owned(raw)
            .ok_or(Unreadable::NotMail)?;

        // Some of it wasn't looked at, and nobody could tell what that would have changed...
        let limits = PartFlags::LIMIT_REACHED | PartFlags::HEADER_LIMIT;

        if message.parts().any(|part| part.flags().intersects(limits)) {
            return Err(Unreadable::TooManyParts);
        }

        // What was signed has to be what is read...
        head.is_sound &= message.root().root_part().offset_body() as usize == head.body;

        let raw = message.raw();
        let from = head.only(raw, "from").and_then(only_mailbox);
        let versions = Versions::of(&message);
        let (text, is_cut) = read_text(&message, versions);

        Ok(Self {
            to: mailboxes(&head, raw, "to"),
            cc: mailboxes(&head, raw, "cc"),
            subject: head.only(raw, "subject").map(subject).unwrap_or_default(),
            sent_at: head.only(raw, "date").and_then(date),
            unproven: Unproven {
                kind: kind(&head, raw, &message, from.as_ref()),
                thread: Thread::read(&head, raw, |_| true),
            },
            layout: Layout::of(&message, raw.get(head.body..).unwrap_or_default(), versions),
            attachments: attachments(&message),
            from,
            text,
            is_cut,
            is_steady: false,
            head,
            message,
        })
    }

    /// The mail as a relaxed signature sees it.
    fn canonical(&self) -> Vec<u8> {
        let raw = self.raw();
        let mut text = Vec::with_capacity(raw.len() + 2);

        for field in &self.head.fields {
            canonical::add_line(&mut text, field.whole(raw));
        }

        text.extend_from_slice(b"\r\n");
        canonical::body(raw.get(self.head.body..).unwrap_or_default(), |piece| {
            text.extend_from_slice(piece);
        });
        text
    }

    /// Whether they say the same, apart from how many spaces there are in a row, which stays unproven.
    fn reads_like(&self, other: &Self) -> bool {
        let is_same = |one: &[u8], other: &[u8]| canonical::squeezed(one).eq(canonical::squeezed(other));
        let is_same_file = |one: &Attachment, two: &Attachment| {
            let (Some(here), Some(there)) = (self.message.part(one.part), other.message.part(two.part)) else {
                return false;
            };
            // Unpacking a large file twice only to find that takes a lot of memory...
            let is_unchanged = here.encoding() == there.encoding()
                && here.is_message() == there.is_message()
                && here.raw_body() == there.raw_body();

            is_same(one.name.as_bytes(), two.name.as_bytes())
                && one.media_type == two.media_type
                && one.inline == two.inline
                // Empty lines at the end of a mail belong to nothing...
                && (is_unchanged || is_same(content(&here).trim_ascii_end(), content(&there).trim_ascii_end()))
        };

        self.from == other.from
            && self.to == other.to
            && self.cc == other.cc
            && self.subject == other.subject
            && self.sent_at == other.sent_at
            && self.unproven == other.unproven
            && self.is_cut == other.is_cut
            && is_same(self.text.as_bytes(), other.text.as_bytes())
            && self.attachments.len() == other.attachments.len()
            && self
                .attachments
                .iter()
                .zip(&other.attachments)
                .all(|(one, two)| is_same_file(one, two))
    }

    /// The mail exactly as it came in.
    pub fn raw(&self) -> &[u8] {
        self.message.raw()
    }

    /// What's in a file. It's only unpacked here, so a mail's files are never all in memory twice.
    pub fn bytes_of(&self, file: &Attachment) -> Vec<u8> {
        self.message
            .part(file.part)
            .map(|part| content(&part).into_owned())
            .unwrap_or_default()
    }
}

impl Thread {
    /// Only from those lines that count.
    pub(super) fn read(head: &Head, raw: &[u8], counts: impl Fn(&str) -> bool) -> Self {
        let read = |name: &str, max| {
            head.only(raw, name)
                .filter(|_| counts(name))
                .map(|value| ids(value, max))
                .unwrap_or_default()
        };

        Self {
            message_id: read("Message-ID", 1).pop(),
            in_reply_to: read("In-Reply-To", 1).pop(),
            references: read("References", MAX_REFERENCES),
        }
    }
}

/// The lines before a mail's text, by their exact place in it, because that's what gets signed.
#[derive(Debug)]
pub(super) struct Head {
    fields: Vec<Field>,
    /// Where the text begins.
    pub(super) body: usize,
    /// Whether every program would read these lines alike. If not, what was signed may not be what
    /// someone sees.
    pub(super) is_sound: bool,
}

#[derive(Debug)]
pub(super) struct Field {
    /// The whole of it, up to and with its last line break.
    whole: Range<usize>,
    name: usize,
}

impl Field {
    pub(super) fn whole<'m>(&self, raw: &'m [u8]) -> &'m [u8] {
        raw.get(self.whole.clone()).unwrap_or_default()
    }

    pub(super) fn name<'m>(&self, raw: &'m [u8]) -> &'m [u8] {
        self.whole(raw).get(..self.name).unwrap_or_default()
    }

    /// Everything after the colon.
    pub(super) fn value<'m>(&self, raw: &'m [u8]) -> &'m [u8] {
        self.whole(raw).get(self.name + 1..).unwrap_or_default()
    }
}

impl Head {
    fn read(raw: &[u8]) -> Result<Self, Unreadable> {
        let mut fields: Vec<Field> = Vec::new();
        let mut is_sound = true;
        let mut at = 0;
        // Whether a line that goes on belongs to the field before it...
        let mut goes_on = false;

        let body = loop {
            let rest = raw.get(at..raw.len().min(MAX_HEAD)).unwrap_or_default();
            let Some(length) = rest.iter().position(|byte| *byte == b'\n').map(|end| end + 1) else {
                if raw.len() > MAX_HEAD {
                    return Err(Unreadable::HeadTooLarge);
                }

                // It ended without an empty line...
                is_sound = false;
                break raw.len();
            };
            let line = &rest[..length];
            let end = at + length;
            let words = line.strip_suffix(b"\r\n").unwrap_or_else(|| {
                is_sound = false;
                &line[..length - 1]
            });

            if words.is_empty() {
                break end;
            }

            is_sound &= !words.iter().any(|byte| matches!(byte, b'\r' | 0));

            if words.starts_with(b" ") || words.starts_with(b"\t") {
                // Some programs take a line of only spaces for the end of the head...
                is_sound &= goes_on && !words.iter().all(|byte| matches!(byte, b' ' | b'\t'));

                if let Some(field) = fields.last_mut().filter(|_| goes_on) {
                    field.whole.end = end;
                }
            } else {
                let name = words
                    .iter()
                    .position(|byte| *byte == b':')
                    .filter(|name| *name > 0 && words[..*name].iter().all(u8::is_ascii_graphic));
                goes_on = name.is_some();
                is_sound &= goes_on;

                if let Some(name) = name {
                    if fields.len() == MAX_FIELDS {
                        return Err(Unreadable::HeadTooLarge);
                    }

                    fields.push(Field { whole: at..end, name });
                }
            }

            at = end;
        };

        if fields.is_empty() {
            return Err(Unreadable::NotMail);
        }

        Ok(Self { fields, body, is_sound })
    }

    pub(super) fn all<'h>(
        &'h self,
        raw: &'h [u8],
        name: &'h str,
    ) -> impl DoubleEndedIterator<Item = &'h Field> + use<'h> {
        self.fields
            .iter()
            .filter(move |field| field.name(raw).eq_ignore_ascii_case(name.as_bytes()))
    }

    pub(super) fn count(&self, raw: &[u8], name: &str) -> usize {
        self.all(raw, name).count()
    }

    /// The value of something a mail may only have once. With two, nobody can say which one counts.
    fn only<'h>(&'h self, raw: &'h [u8], name: &str) -> Option<&'h [u8]> {
        let mut found = self
            .fields
            .iter()
            .filter(|field| field.name(raw).eq_ignore_ascii_case(name.as_bytes()));
        let first = found.next()?;

        found.next().is_none().then(|| first.value(raw))
    }

    /// Every value of a field, in small letters.
    fn values<'h>(&'h self, raw: &'h [u8], name: &'h str) -> impl Iterator<Item = String> + use<'h> {
        self.all(raw, name)
            .map(|field| String::from_utf8_lossy(field.value(raw)).trim().to_ascii_lowercase())
    }
}

/// The one sender. Programs differ in how they read an odd line, so anything but one plain address,
/// maybe with a name, counts as none.
fn only_mailbox(value: &[u8]) -> Option<Mailbox> {
    let plain = without_quotes(std::str::from_utf8(value).ok()?)?;
    let plain = plain.trim_ascii();
    let address = match plain.split_once('<') {
        Some((_, rest)) => rest.strip_suffix('>')?,
        None => plain,
    };

    if plain.contains([',', ';', ':']) {
        return None;
    }

    let address = normalize(address)?;
    let parsed = HeaderForm::Addresses.parse(value);
    let list = parsed.value().as_address()?;
    let mut all = list.mailboxes();
    let mailbox = Mailbox::new(all.next()?)?;

    (all.next().is_none() && !list.has_groups() && mailbox.address == address).then_some(mailbox)
}

/// The same line with a mark for everything in quotes, and a space for every comment. None if one of
/// them never ends.
fn without_quotes(value: &str) -> Option<String> {
    let mut plain = String::with_capacity(value.len());
    let mut quoted = false;
    let mut comments = 0_usize;
    let mut chars = value.chars();

    while let Some(char) = chars.next() {
        match char {
            '\\' if quoted || comments > 0 => {
                chars.next()?;
            }
            '"' if comments == 0 => {
                quoted = !quoted;
                plain.push('"');
            }
            _ if quoted => {}
            '(' => {
                comments += 1;
                plain.push(' ');
            }
            ')' => comments = comments.checked_sub(1)?,
            _ if comments > 0 => {}
            _ => plain.push(char),
        }
    }

    (!quoted && comments == 0).then_some(plain)
}

fn mailboxes(head: &Head, raw: &[u8], name: &str) -> Vec<Mailbox> {
    let Some(value) = head.only(raw, name) else {
        return Vec::new();
    };
    let parsed = HeaderForm::Addresses.parse(value);

    parsed
        .value()
        .as_address()
        .map(|list| list.mailboxes().filter_map(Mailbox::new).take(MAX_RECIPIENTS).collect())
        .unwrap_or_default()
}

impl Mailbox {
    fn new(mailbox: mail_parser::Mailbox) -> Option<Self> {
        let address = normalize(mailbox.address()?)?;
        let name = mailbox
            .name()
            .map(|name| one_line(name, MAX_NAME))
            .filter(|name| !name.is_empty())
            // A name such as `ada@example.com` before another address is there to deceive...
            .filter(|name| !name.contains(['@', '＠', '﹫']) || name.eq_ignore_ascii_case(&address));

        Some(Self { name, address })
    }
}

/// An address in the one way we write it. None if it isn't a plain one.
pub fn normalize(address: &str) -> Option<String> {
    let (local, domain) = address.trim_ascii().rsplit_once('@')?;
    let is_plain = |char: char| {
        if char.is_ascii() {
            char.is_ascii_alphanumeric() || "!#$%&'*+-/=?^_`{|}~.".contains(char)
        } else {
            char.is_alphanumeric()
        }
    };

    // An encoded word reads as another address in some programs...
    if local.is_empty() || local.len() > 64 || !local.chars().all(is_plain) || local.contains("=?") {
        return None;
    }

    // Only plain letters, because a Kelvin sign would become a `k`...
    Some(format!("{}@{}", local.to_ascii_lowercase(), normalize_domain(domain)?))
}

/// A domain as DNS has it, so that two are the same exactly if this is.
pub(super) fn normalize_domain(domain: &str) -> Option<String> {
    let is_plain = |char: char| char.is_alphanumeric() || matches!(char, '-' | '.');

    if domain.len() > 253 || !domain.chars().all(is_plain) {
        return None;
    }

    let written = domain;
    let Ok(Host::Domain(domain)) = Host::parse(written) else {
        return None;
    };

    // DNS turns wide letters and the like into plain ones, so one has to be written as it reads...
    if !written.is_ascii() && domain_to_unicode(&domain) != written.to_ascii_lowercase() {
        return None;
    }

    let is_label = |label: &str| {
        (1..=63).contains(&label.len())
            && label
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    };

    (domain.len() <= 253 && domain.contains('.') && domain.split('.').all(is_label)).then_some(domain)
}

fn subject(value: &[u8]) -> String {
    let parsed = HeaderForm::Text.parse(value);

    one_line(parsed.value().as_text().unwrap_or_default(), MAX_SUBJECT)
}

/// Text without line breaks and other control characters, at most this many bytes of it.
fn one_line(text: &str, max: usize) -> String {
    let cut = &text[..text.floor_char_boundary(max)];

    cut.split(|char: char| char.is_whitespace() || char.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn date(value: &[u8]) -> Option<Timestamp> {
    let date = HeaderForm::Date.parse(value).value().as_datetime()?;

    Timestamp::from_second(date.to_timestamp()).ok()
}

/// The last few `<id@host>` in a line, in their order. It looks from the end, so a line without end
/// costs nothing.
fn ids(value: &[u8], max: usize) -> Vec<String> {
    let mut found: Vec<String> = value
        .rsplit(|byte| *byte == b'<')
        .filter_map(|rest| {
            let end = rest.iter().take(MAX_ID).position(|byte| *byte == b'>')?;
            let id = std::str::from_utf8(&rest[..end]).ok()?;

            (!id.is_empty() && id.bytes().all(|byte| byte.is_ascii_graphic())).then(|| format!("<{id}>"))
        })
        .take(max)
        .collect();

    found.reverse();
    found
}

/// Every copy of a field counts, so one that says `no` can't hide another.
fn kind(head: &Head, raw: &[u8], message: &Message, from: Option<&Mailbox>) -> Kind {
    let has = |name: &str| head.count(raw, name) > 0;
    let says = |name: &str, words: &[&str]| {
        head.values(raw, name).any(|value| {
            value
                .split(|char: char| !char.is_ascii_alphanumeric() && !matches!(char, '-' | '_'))
                .any(|word| words.contains(&word))
        })
    };
    let local = from.map_or("", |from| from.address.split('@').next().unwrap_or_default());
    let is_report = message.is_content_type("multipart", "report")
        || message.root().parts().any(|part| {
            part.is_content_type("message", "delivery-status")
                || part.is_content_type("message", "disposition-notification")
        });

    if is_report
        || has("x-failed-recipients")
        || head.values(raw, "return-path").any(|value| value == "<>")
        || matches!(local, "mailer-daemon" | "postmaster")
    {
        Kind::Bounce
    } else if has("list-id") || has("list-post") || has("mailing-list") || says("precedence", &["list"]) {
        Kind::List
    } else if has("list-unsubscribe") || says("precedence", &["bulk", "junk"]) {
        Kind::Bulk
    } else if head
        .values(raw, "auto-submitted")
        .any(|value| value.split([';', '(', ' ']).next() != Some("no"))
        || says("precedence", &["auto_reply", "auto-reply"])
        || says("x-auto-response-suppress", &["all", "oof", "autoreply"])
        || ["x-autoreply", "x-autorespond", "x-autoresponder"].into_iter().any(has)
        || matches!(local.replace(['-', '_', '.'], "").as_str(), "noreply" | "donotreply")
    {
        Kind::Automatic
    } else {
        Kind::Personal
    }
}

/// The text of a mail, and whether there was more. It's the plain one if there is any, because the
/// HTML beside it can hide words in more ways than anyone can check. What's in there twice is only read
/// once.
fn read_text(message: &Message, versions: Versions) -> (String, bool) {
    let root = message.root();
    let is_new = |part: &MessagePart| versions != Versions::Same(part.id());
    let (plain, is_cut) = join(root.text_body().filter(is_new));

    if plain.is_empty() && !is_cut {
        join(root.html_body())
    } else {
        (plain, is_cut)
    }
}

fn join<'m>(parts: impl Iterator<Item = MessagePart<'m>>) -> (String, bool) {
    let mut whole = String::new();

    for part in parts.filter(MessagePart::is_text) {
        let is_html = part.is_content_type("text", "html");
        let Some(text) = part.text_prefix_bytes(MAX_READ) else {
            continue;
        };
        // One character may take up to four bytes, so this is as close as it can stop...
        let is_cut = text.len() > MAX_READ - 4;
        let text = if is_html {
            match page_text::read_all(&text, Instant::now() + READ_HTML_FOR) {
                Some(read) => read,
                None => return (whole, true),
            }
        } else {
            text.replace("\r\n", "\n")
        };
        let text = text.trim();

        if text.is_empty() {
            if is_cut {
                return (whole, true);
            }

            continue;
        }

        if !whole.is_empty() {
            whole.push_str("\n\n");
        }

        whole.push_str(text);

        // Anyone can add spaces to a signed text, and they mustn't push its end out...
        if whole.len() > MAX_TEXT {
            whole = String::from_utf8_lossy(&canonical::squeezed(whole.as_bytes()).collect::<Vec<_>>()).into_owned();
        }

        if is_cut || whole.len() > MAX_TEXT {
            whole.truncate(whole.floor_char_boundary(MAX_TEXT));
            return (whole, true);
        }
    }

    (whole, false)
}

fn attachments(message: &Message) -> Vec<Attachment> {
    message
        .root()
        .parts()
        // A picture between the texts is one too...
        .filter(|part| part.is_attachment() || !part.is_text() && !part.is_multipart())
        .map(|part| {
            let media_type = part
                .content_type()
                .and_then(|kind| Some(format!("{}/{}", kind.ctype(), kind.subtype()?).to_ascii_lowercase()))
                .filter(|kind| {
                    kind.len() <= 100
                        && kind
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || b"/.+-_".contains(&byte))
                })
                .unwrap_or_else(|| "application/octet-stream".to_owned());
            let name = part.attachment_name().unwrap_or_default();
            let fallback = if media_type == "message/rfc822" { "mail.eml" } else { "" };

            Attachment {
                name: safe_name(if name.trim().is_empty() { fallback } else { name }),
                media_type,
                size: match part.nested() {
                    Some(_) => part.raw_body().len(),
                    None => part.decoded_len(),
                },
                inline: match part.content_disposition() {
                    Some(kind) => kind.ctype().eq_ignore_ascii_case("inline"),
                    None => part.content_id().is_some(),
                },
                has_loose_spaces: has_loose_spaces(&part),
                has_open_end: has_open_end(message, &part),
                part: part.id(),
            }
        })
        .collect()
}

/// A relaxed signature counts any run of spaces as one and leaves out those at the end of a line, so it
/// can't say how many a file had. Base64 has none that mean anything, and quoted-printable only within a
/// line.
fn has_loose_spaces(part: &MessagePart) -> bool {
    match part.encoding() {
        Encoding::Base64 => false,
        Encoding::QuotedPrintable => part.raw_body().iter().any(|byte| matches!(byte, b' ' | b'\t')),
        Encoding::None => true,
    }
}

/// Empty lines at the end of a mail aren't signed. Only a line between parts can end a file before them,
/// unless they mean nothing in it.
fn has_open_end(message: &Message, part: &MessagePart) -> bool {
    let end = part.raw_body().as_ptr_range().end as usize - message.raw().as_ptr() as usize;
    let after = message.raw().get(end..).unwrap_or_default().trim_ascii_start();

    part.encoding() != Encoding::Base64 && !after.starts_with(b"--")
}

fn content<'m>(part: &MessagePart<'m>) -> std::borrow::Cow<'m, [u8]> {
    if part.is_message() {
        part.raw_body().into()
    } else {
        part.decoded()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "From: Ada <ada@example.com>\r\nTo: box@example.net\r\nSubject: Hi\r\n";

    fn read(raw: impl Into<Vec<u8>>) -> Mail {
        Mail::read(raw.into()).expect("a mail")
    }

    fn with(line: &str) -> Mail {
        read(format!("{HEAD}{line}\r\n\r\nHello"))
    }

    fn from(line: &str) -> Option<(Option<String>, String)> {
        read(format!("From: {line}\r\nTo: box@example.net\r\n\r\nHello"))
            .from
            .map(|from| (from.name, from.address))
    }

    #[test]
    fn a_mail_is_read() {
        let mail = read(
            "From: =?utf-8?q?Ada_L=C3=B6we?= <Ada@Example.com>\r\n\
             To: \"Box, the\" <box+ada@example.net>, nanos: x@example.net, y@example.net;\r\n\
             Cc: grace@example.org\r\n\
             Subject: =?utf-8?b?w5w=?= long\r\n\tsubject\r\n\
             Date: Tue, 1 Dec 2026 11:00:00 +0100\r\n\
             Message-ID: <two@example.com>\r\n\
             In-Reply-To: <one@example.net>\r\n\
             References: <zero@example.net>\r\n <one@example.net>\r\n\
             Content-Type: multipart/mixed; boundary=a\r\n\r\n\
             --a\r\nContent-Type: multipart/alternative; boundary=b\r\n\r\n\
             --b\r\nContent-Type: text/plain; charset=iso-8859-1\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n\
             Gr=FC=DFe\r\nAda\r\n\
             --b\r\nContent-Type: text/html\r\n\r\n<p>Other words\r\n--b--\r\n\
             --a\r\nContent-Type: application/pdf; name=\"../../r\u{202e}eport.pdf\"\r\n\
             Content-Disposition: attachment\r\nContent-Transfer-Encoding: base64\r\n\r\nSGVs\r\nbG8=\r\n\
             --a\r\nContent-Type: message/rfc822\r\n\r\nFrom: eve@example.org\r\nSubject: Inner\r\n\r\nInner text\r\n--a--\r\n",
        );

        assert_eq!(
            mail.from,
            Some(Mailbox {
                name: Some("Ada Löwe".to_owned()),
                address: "ada@example.com".to_owned()
            })
        );
        let to: Vec<&str> = mail.to.iter().map(|to| to.address.as_str()).collect();
        assert_eq!(to, ["box+ada@example.net", "x@example.net", "y@example.net"]);
        assert_eq!(mail.cc[0].address, "grace@example.org");
        assert_eq!(mail.subject, "Ü long subject");
        assert_eq!(mail.sent_at.expect("a date").to_string(), "2026-12-01T10:00:00Z");
        assert_eq!(mail.unproven.thread.message_id.as_deref(), Some("<two@example.com>"));
        assert_eq!(mail.unproven.thread.in_reply_to.as_deref(), Some("<one@example.net>"));
        assert_eq!(
            mail.unproven.thread.references,
            ["<zero@example.net>", "<one@example.net>"]
        );
        assert_eq!((mail.text.as_str(), mail.is_cut), ("Grüße\nAda", false));
        assert_eq!(mail.unproven.kind, Kind::Personal);

        let [pdf, inner] = mail.attachments.as_slice() else {
            panic!("{:?}", mail.attachments)
        };
        assert_eq!(
            (pdf.name.as_str(), pdf.media_type.as_str(), pdf.size, pdf.inline),
            ("report.pdf", "application/pdf", 5, false)
        );
        assert_eq!(mail.bytes_of(pdf), b"Hello");
        assert_eq!(
            (inner.name.as_str(), inner.media_type.as_str()),
            ("mail.eml", "message/rfc822")
        );
        assert_eq!(mail.bytes_of(inner).len(), inner.size);
        assert!(mail.bytes_of(inner).starts_with(b"From: eve@example.org"));
    }

    #[test]
    fn only_one_plain_sender_counts() {
        let ada = |name: Option<&str>| Some((name.map(str::to_owned), "ada@example.com".to_owned()));

        assert_eq!(from("ada@example.com"), ada(None));
        assert_eq!(from("<ada@example.com>"), ada(None));
        assert_eq!(
            from("ada@example.com (Ada)").map(|from| from.1),
            ada(None).map(|from| from.1)
        );
        assert_eq!(
            from("\"Example, Ada\"\r\n <ada@example.com>"),
            ada(Some("Example, Ada"))
        );

        for odd in [
            "",
            "ada",
            "ada@example.com, eve@example.org",
            "Ada <ada@example.com>, Eve <eve@example.org>",
            "Ada <ada@example.com> <eve@example.org>",
            "<ada@example.com> eve@example.org",
            "team: ada@example.com;",
            "team: ada@example.com, eve@example.org;",
            "<@example.org:ada@example.com>",
            "\"ada\"@example.com",
            "ada(x)@example.com",
            "\"never closed <ada@example.com>",
            "Ada (never closed <ada@example.com>",
            "=?utf-8?q?ada=40example.com?=",
            "=?utf-8?q?ada?=@example.com",
            "=?utf-8?q?ada=40example.com=3E?= <eve@example.org",
            "ada@localhost",
            "ada@example.com.",
            "ada@[192.0.2.1]",
            "ada@192.0.2.1",
            "ada@exa_mple.com",
            "ada @example.com",
            "ada@example.com\0",
        ] {
            assert_eq!(from(odd), None, "{odd}");
        }

        let twice = read("From: ada@example.com\r\nFrom: eve@example.org\r\n\r\n");
        assert_eq!(twice.from, None);
    }

    #[test]
    fn a_name_cant_pass_for_an_address() {
        for name in [
            "\"ada@example.com\"",
            "=?utf-8?q?ada=40example=2Ecom?=",
            "=?utf-8?b?YWRh77ygZXhhbXBsZS5jb20=?=",
            "ada@example.com",
            "=?utf-8?q?=22ada=40example=2Ecom=22_=3Cada=40example=2Ecom=3E?=",
        ] {
            let found = from(&format!("{name} <eve@example.org>"));
            assert_eq!(found, Some((None, "eve@example.org".to_owned())), "{name}");
        }

        // Many programs just repeat the address...
        let same = from("\"ada@example.com\" <ada@example.com>").expect("a sender");
        assert_eq!(same.0.as_deref(), Some("ada@example.com"));
    }

    #[test]
    fn domains_that_look_alike_arent_the_same() {
        assert_eq!(normalize_domain("Example.COM").as_deref(), Some("example.com"));
        assert_eq!(
            normalize_domain("bücher.example").as_deref(),
            Some("xn--bcher-kva.example")
        );
        assert_eq!(
            normalize_domain("XN--bcher-kva.example").as_deref(),
            Some("xn--bcher-kva.example")
        );
        // The first letter is Cyrillic...
        assert!(normalize_domain("еxample.com").is_some_and(|domain| domain.starts_with("xn--")));

        for odd in [
            "",
            "com",
            "a..com",
            ".example.com",
            "example.com.",
            "xn--a.com",
            "a b.com",
            "a%2eb.com",
        ] {
            assert_eq!(normalize_domain(odd), None, "{odd}");
        }
    }

    #[test]
    fn letters_that_turn_into_others_make_no_address() {
        // A Kelvin sign, a long s, a dotted capital I, wide letters, and spaces that aren't plain ones...
        for odd in [
            "\u{212a}arl@example.com",
            "ada@\u{212a}arl.example.com",
            "ada@example\u{ff0e}com",
            "ada@\u{ff45}xample.com",
            "ada@example.\u{24d2}om",
            "\u{a0}ada@example.com",
            "ada@example.com\u{3000}",
            "ada@\u{17f}ub.example.com",
            "ada@b\u{fc}\u{212a}her.example",
            "ada@B\u{dc}CHER.example",
        ] {
            let address = from(odd).map(|from| from.1);
            assert!(
                address.as_deref().is_none_or(|address| !address.is_ascii()),
                "{odd:?} became {address:?}"
            );
        }

        // They stay what they are...
        assert_eq!(
            from("\u{d6}@example.com").map(|from| from.1).as_deref(),
            Some("\u{d6}@example.com")
        );
        assert_eq!(
            from("KARL@example.com").map(|from| from.1).as_deref(),
            Some("karl@example.com")
        );
    }

    #[test]
    fn html_is_read_without_what_nobody_sees() {
        let html = |body: &str| read(format!("{HEAD}Content-Type: text/html\r\n\r\n{body}")).text;

        assert_eq!(
            html(
                "<style>p{}</style><p>Seen <a href='https://example.com/x'>here</a></p>\
                 <div style='display:none'>secret</div><footer>End</footer>"
            ),
            "Seen [here](https://example.com/x)\n\nEnd"
        );

        // An empty plain part doesn't hide the other one...
        let both = read(format!(
            "{HEAD}Content-Type: multipart/alternative; boundary=b\r\n\r\n--b\r\n\r\n \r\n\
             --b\r\nContent-Type: text/html\r\n\r\n<b>Words</b>\r\n--b--"
        ));
        assert_eq!(both.text, "Words");
    }

    #[test]
    fn a_program_is_told_from_a_person() {
        for (line, kind) in [
            ("X-Other: 1", Kind::Personal),
            ("Auto-Submitted: no", Kind::Personal),
            ("Auto-Submitted: No (really)", Kind::Personal),
            ("Auto-Submitted: auto-replied; owner=x", Kind::Automatic),
            ("Auto-Submitted: no\r\nAuto-Submitted: auto-generated", Kind::Automatic),
            ("Precedence: auto_reply", Kind::Automatic),
            ("X-Auto-Response-Suppress: DR, OOF", Kind::Automatic),
            ("X-Autoreply: yes", Kind::Automatic),
            ("Precedence: bulk", Kind::Bulk),
            ("List-Unsubscribe: <https://example.com>", Kind::Bulk),
            ("Precedence: list", Kind::List),
            ("list-id: <x.example.com>", Kind::List),
            ("Return-Path: <>", Kind::Bounce),
            ("Return-Path: <ada@example.com>", Kind::Personal),
            ("Content-Type: multipart/report; boundary=x", Kind::Bounce),
        ] {
            let mail = with(line);
            assert_eq!(mail.unproven.kind, kind, "{line}");
            assert_eq!(mail.unproven.kind.may_be_answered(), kind == Kind::Personal);
        }

        for (sender, kind) in [("MAILER-DAEMON", Kind::Bounce), ("no-reply", Kind::Automatic)] {
            let mail = read(format!("From: {sender}@example.com\r\n\r\n"));
            assert_eq!(mail.unproven.kind, kind, "{sender}");
        }
    }

    #[test]
    fn a_head_that_programs_read_differently_isnt_sound() {
        assert!(with("X-Other: 1\r\n 2").head.is_sound);

        for line in [
            "no colon",
            "Subject : two",
            "X-Other: 1\r\n \r\nSubject: two",
            "X-Other: 1\nSubject: two",
            "X-Other: 1\rSubject: two",
            "X-Other: 1\0",
            ": nothing",
        ] {
            assert!(!with(line).head.is_sound, "{line:?}");
        }

        assert!(!read("From: ada@example.com\r\n").head.is_sound);
        assert!(!read(" folded\r\nFrom: ada@example.com\r\n\r\n").head.is_sound);
    }

    #[test]
    fn what_goes_into_a_reply_cant_break_its_lines() {
        let mail = with("Message-ID: <a b@example.com> <c@example.com>\r\nReferences: <\u{e9}> <d\r\n e> <f> g");

        assert_eq!(mail.unproven.thread.message_id.as_deref(), Some("<c@example.com>"));
        assert_eq!(mail.unproven.thread.references, ["<f>"]);
        assert_eq!(
            read("From: a@example.com\r\nSubject: =?utf-8?q?a=0D=0ABcc:_b?=\r\n\r\n").subject,
            "a Bcc: b"
        );
    }

    #[test]
    fn a_mail_that_isnt_one_is_refused() {
        let error = |raw: Vec<u8>| Mail::read(raw).expect_err("refused");

        assert_eq!(error(Vec::new()), Unreadable::NotMail);
        assert_eq!(error(b"\r\nHello".to_vec()), Unreadable::NotMail);
        assert_eq!(error(vec![b'a'; MAX_BYTES + 1]), Unreadable::TooLarge);
        assert_eq!(error(vec![b'a'; MAX_HEAD + 1]), Unreadable::HeadTooLarge);
        assert_eq!(
            error(format!("{HEAD}{}\r\n", "a: b\r\n".repeat(MAX_FIELDS)).into()),
            Unreadable::HeadTooLarge
        );
        assert_eq!(
            error(format!("{HEAD}X: {}\r\n\r\n", " a\r\n".repeat(MAX_HEAD / 4)).into()),
            Unreadable::HeadTooLarge
        );
    }

    #[test]
    fn a_mail_of_many_parts_is_refused() {
        let many = |count: usize| {
            Mail::read(
                format!(
                    "{HEAD}Content-Type: multipart/mixed; boundary=a\r\n\r\n{}",
                    "--a\r\nContent-Type: application/pdf\r\n\r\nx\r\n".repeat(count)
                )
                .into(),
            )
            .map(|mail| mail.attachments.len())
        };
        assert_eq!(many(100), Ok(100));
        assert_eq!(many(10_000), Err(Unreadable::TooManyParts));

        let deep = |levels: usize| {
            let mut raw = HEAD.to_owned();

            for level in 0..levels {
                raw += &format!("Content-Type: multipart/mixed; boundary=b{level}\r\n\r\n--b{level}\r\n");
            }

            Mail::read(format!("{raw}\r\nHello").into()).map(|mail| mail.text)
        };
        assert_eq!(deep(5), Ok("Hello".to_owned()));
        assert_eq!(deep(1_000), Err(Unreadable::TooManyParts));
    }

    #[test]
    fn a_small_mail_never_becomes_a_large_one() {
        let ids = "<a@example.com> ".repeat(MAX_HEAD / 40);
        let people = "a@example.com, ".repeat(MAX_HEAD / 60);
        let mail = read(format!(
            "From: a@example.com\r\nTo: {people}\r\nReferences: {ids}\r\n\r\nHello"
        ));
        assert_eq!(
            (mail.unproven.thread.references.len(), mail.to.len()),
            (MAX_REFERENCES, MAX_RECIPIENTS)
        );

        let mail = with(&format!("X: 1\r\n\r\n{}", "é".repeat(MAX_TEXT)));
        assert!(mail.is_cut && mail.text.len() <= MAX_TEXT, "{}", mail.text.len());

        // Bytes that take three times the room as text, links that all have a long address, and HTML
        // that's longer than what is read of it...
        for body in [
            format!(
                "Content-Type: text/plain; charset=windows-1252\r\n\r\n{}",
                "=80".repeat(400_000)
            ),
            format!(
                "Content-Type: text/html\r\n\r\n<base href='https://example.com/{}/'>{}",
                "b".repeat(1_900),
                "<a href=x>y</a>".repeat(100_000)
            ),
            format!(
                "Content-Type: text/html\r\n\r\n<b>a</b>{}",
                " <i></i>".repeat(MAX_READ / 8)
            ),
            format!("Content-Type: text/html\r\n\r\n{}", "<div>a".repeat(300_000)),
        ] {
            let mail = read(format!("{HEAD}Content-Transfer-Encoding: quoted-printable\r\n{body}"));
            assert!(mail.is_cut && mail.text.len() <= MAX_TEXT, "{}", mail.text.len());
        }

        // A mail packed inside another, again and again, stays one file...
        let mut inner = format!("{HEAD}\r\nHello");

        for _ in 0..5 {
            inner = format!(
                "{HEAD}Content-Type: message/rfc822\r\nContent-Transfer-Encoding: base64\r\n\r\n{}",
                base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &inner)
            );
        }

        let length = inner.len();
        let mail = read(inner);
        assert_eq!(mail.attachments.len(), 1);
        assert!(mail.attachments[0].size < length && mail.text.is_empty());
    }
}
