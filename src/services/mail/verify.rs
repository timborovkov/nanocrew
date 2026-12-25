//! Checks who sent a mail by its DKIM signature (RFC 6376, 8301 and 8463), and by nothing else.
//!
//! It's stricter than a mail server is, which only sorts out spam: here the answer decides whose words
//! these are. So it only counts a signature from exactly the sender's own domain that covers all a
//! person would go by. What other servers wrote into the mail, such as `Authentication-Results`, is
//! never looked at, because anyone can write that.
//!
//! Those are the sender, recipients, subject, date and text, and how the text is to be read. A line for
//! one of them has to be on the signature's list even if the mail has none, or nobody would notice
//! that it was taken out. Only two things may be missing there, because many leave them out: a `Cc`
//! that the mail doesn't have, so one can have been taken out, and what `layout` finds certain by
//! itself. And as most signatures let spaces change, a mail has to read the same in the one form they
//! vouch for, see `canonical`. The number of spaces in a row stays unproven then, as `Mail` says.
//!
//! What it can't tell: whether the domain checks which of its own people writes, whether someone else
//! is in that mailbox, and whether the same mail came before. `Proof::fingerprints` is for the last.
//! Nor can it tell two things if `Content-Type` is unsigned, because what is signed is the same to the
//! letter: that a mail was nothing but one text file, and that it was nothing but the pasted parts of
//! someone else's mail, from the first line between them to the last. Those then count as its own.

use std::fmt;
use std::time::Duration;

use aws_lc_rs::digest::{self, SHA256};
use aws_lc_rs::signature::{
    ED25519, RSA_PKCS1_1024_8192_SHA256_FOR_LEGACY_USE_ONLY as RSA_SHA256, UnparsedPublicKey, VerificationAlgorithm,
};
use base64::Engine;
use base64::alphabet;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig, URL_SAFE_NO_PAD};
use laravel::time::Timestamp;
use tokio::time::{Instant, timeout_at};

use super::canonical;
use super::message::{Attachment, Head, Mail, Thread, normalize_domain};
use super::{Dns, MAX_KEY, MAX_KEYS};

/// How long all of a mail's lookups may take together.
const LOOK_UP_FOR: Duration = Duration::from_secs(10);

/// How many signatures of the sender's domain are checked. Each can take a lookup, and real mails
/// have one or two.
const MAX_SIGNATURES: usize = 5;
const MAX_TAGS: usize = 40;
const MAX_SIGNED_FIELDS: usize = 200;

/// RFC 8301 allows no smaller RSA key. Many domains still have one of exactly this size.
const MIN_RSA_BITS: usize = 1024;

/// How far the sender's clock may be ahead, in seconds.
const CLOCKS_DIFFER_BY: i64 = 60 * 60;

/// What a mail may only have once (RFC 5322 and 2045). A second one could be shown instead of the one
/// that was signed.
const ONCE: [&str; 14] = [
    "From",
    "To",
    "Cc",
    "Subject",
    "Date",
    "Message-ID",
    "In-Reply-To",
    "References",
    "Reply-To",
    "Sender",
    "Content-Type",
    "Content-Transfer-Encoding",
    "Content-Disposition",
    "MIME-Version",
];

/// Whether a mail's sender is who it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The domain of `Mail::from` vouches for its sender, recipients, subject, date, text and files, and
    /// for `Proof::thread`. It doesn't for `Mail::unproven`.
    Verified(Proof),
    /// Everything is proven but how its text is to be read. So its sender wrote this mail to these people, but
    /// someone who has it could have made it say something else. Never act on it unless its sender looked at
    /// it and says that it's theirs.
    TextInDoubt(Why, Box<Proof>),
    /// With what a signature of the sender's domain that's real still says, if there is one. It never makes
    /// the mail count, but save its `fingerprints`: the same mail could come back changed so that it does.
    NotVerified(Why, Option<Box<Proof>>),
    /// The key of this domain couldn't be looked up. Try again later, and don't count it as a no.
    CantTell(String),
}

/// What a valid signature says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proof {
    /// Anyone who has a signed mail can send it again, maybe with some of its signatures left out or
    /// with one that was made for someone else. So save all of these, and if any of a new mail's was
    /// seen before, it's the same mail. There are at most seven.
    pub fingerprints: Vec<String>,
    /// The fingerprint of what it says, without who it was for. Save it with the others, so the same mail is
    /// known if it comes back with only a signature that leaves out the recipients. Never refuse a
    /// verified mail for it: two of them can say the same to different people.
    pub without_recipients: String,
    /// The time to go by for a limit on how old a mail may be: the earliest of its date and of when it was
    /// signed.
    pub made_at: Timestamp,
    /// The latest that it can be with another of its signatures, which is its date. That can be ahead if a
    /// clock is wrong, so keep the fingerprints until the limit has passed from then on, not from when the
    /// mail came.
    pub latest_at: Timestamp,
    /// Whether not even the number of spaces in it can have changed.
    pub has_exact_spaces: bool,
    /// Which mail this is and which it answers, as far as that's signed.
    pub thread: Thread,
}

impl Proof {
    /// Whether what's in this file is exactly what the sender sent. If not, only spaces, tabs and empty
    /// lines at the end can have changed, but those can turn a program or a table into another one.
    pub fn covers(&self, file: &Attachment) -> bool {
        !file.has_open_end && (self.has_exact_spaces || !file.has_loose_spaces)
    }
}

/// Why nobody can say that a mail is from its sender. As text, it's for whoever sent it or runs the
/// mailbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// The lines at its start aren't written as they must be.
    Damaged,
    /// It doesn't name exactly one sender.
    NoOneSender,
    NoDate,
    /// It has more than one of these.
    Twice(&'static str),
    Unsigned {
        domain: String,
    },
    /// Only another domain signed it.
    SignedByAnother {
        domain: String,
        by: String,
    },
    TooManySignatures,
    /// The signature isn't written as it must be, or in a way we don't know.
    Garbled,
    /// It's signed in a way that's too weak by now.
    Outdated,
    /// It covers only the first part of the text (`l=`), so anyone could have added more.
    PartlySigned,
    /// The subject isn't covered.
    SubjectNotSigned,
    /// The date isn't covered.
    DateNotSigned,
    /// The words are its sender's, but how they're to be read isn't covered, and there's more than one
    /// way. So someone who has the mail could have made it say something else.
    LayoutNotSigned {
        in_parts: bool,
    },
    /// With other spaces, which the signature allows, it says something else.
    SpacesMatter,
    /// The sender, subject and text are proven, and only who it was for isn't. Someone who has the mail
    /// could have sent it on to a nano, so never take it as said to one. The proof is always there.
    RecipientsNotSigned,
    Expired,
    /// It was signed, or written if it doesn't say when, later than now.
    FromTheFuture,
    /// It isn't what was signed, or it was signed with another key.
    Changed,
    NoKey {
        domain: String,
    },
    KeyRevoked {
        domain: String,
    },
    /// What's published there is no key for this signature.
    BadKey {
        domain: String,
    },
    KeyTooShort {
        domain: String,
    },
    /// The domain says that it's only trying out signing (`t=y`).
    OnlyTesting {
        domain: String,
    },
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Damaged => f.write_str(
                "The technical lines at the start of this mail are damaged, so nobody can say what was signed. \
                 Send it again, from another mail program if it happens again.",
            ),
            Self::NoOneSender => f.write_str(
                "This mail doesn't name exactly one sender in the usual way. Send it from one ordinary address.",
            ),
            Self::NoDate => {
                f.write_str("This mail doesn't say when it was written. Send it from an ordinary mail program.")
            }
            Self::Twice(field) => write!(
                f,
                "This mail has more than one \"{field}\" line, so nobody can say which one was signed. That can be a \
                 sign of a forged mail.",
            ),
            Self::Unsigned { domain } => write!(
                f,
                "This mail has no signature. Turn on DKIM for {domain} at its mail provider, or write from an address \
                 whose provider signs mail.",
            ),
            Self::SignedByAnother { domain, by } => write!(
                f,
                "This mail is signed by {by} and not by {domain}, where its sender's address is. Turn on DKIM for \
                 {domain} at its mail provider.",
            ),
            Self::TooManySignatures => {
                f.write_str("This mail has far more signatures than a real one, so they weren't checked.")
            }
            Self::Garbled => f.write_str(
                "This mail's signature can't be read. If that happens with every mail from this sender, their mail \
                 provider has to look at how it signs.",
            ),
            Self::Outdated => f.write_str(
                "This mail is signed in an old way that's easy to forge. The sender's mail provider has to sign with \
                 rsa-sha256.",
            ),
            Self::PartlySigned => f.write_str(
                "This mail's signature covers only a part of its text, so the rest could be from anyone. The sender's \
                 mail provider has to sign all of it, without l=.",
            ),
            Self::SubjectNotSigned => f.write_str(
                "This mail's signature leaves out the subject, so that could be from anyone. The sender's mail \
                 provider has to sign it too.",
            ),
            Self::DateNotSigned => f.write_str(
                "This mail's signature leaves out the date, so it could be an old mail. The sender's mail provider \
                 has to sign it too.",
            ),
            Self::LayoutNotSigned { in_parts: true } => f.write_str(
                "This mail's signature leaves out how its text is laid out, and it can be read in more than one way. \
                 So someone else could have changed what it says. Write it anew with only text and files, without a \
                 designed layout or an invitation, or have the mail provider sign Content-Type too.",
            ),
            Self::LayoutNotSigned { in_parts: false } => f.write_str(
                "This mail's signature leaves out how its text is written down, and it can be read in more than one \
                 way. So someone else could have changed what it says. Make one word bold, because then most programs \
                 send it in a way that's certain, or have the mail provider sign Content-Type, \
                 Content-Transfer-Encoding and Content-Disposition too.",
            ),
            Self::SpacesMatter => f.write_str(
                "This mail has spaces where they can change how it's read, and its signature lets anyone change \
                 those. So someone else could have changed what it says. Write it anew, from another mail program if \
                 it happens again.",
            ),
            Self::RecipientsNotSigned => f.write_str(
                "This mail is from its sender, but its signature leaves out who it was for. So someone else could \
                 have sent it on. The sender's mail provider has to sign To and Cc too.",
            ),
            Self::Expired => {
                f.write_str("This mail's signature had already expired when the mail came in. Send it again.")
            }
            Self::FromTheFuture => f.write_str(
                "This mail was written or signed at a time that's still to come. The clock of the sender's mail server, or of \
                 the one Nanocrew runs on, is wrong.",
            ),
            Self::Changed => f.write_str(
                "This mail isn't what its sender's domain signed. Forwarding and mailing lists often change mails on \
                 their way, so send it directly.",
            ),
            Self::NoKey { domain } => write!(
                f,
                "This mail is signed, but {domain} doesn't publish the key to check it with. Look at the DKIM entry in \
                 its DNS settings.",
            ),
            Self::KeyRevoked { domain } => write!(
                f,
                "This mail is signed with a key that {domain} has withdrawn. Its mail provider has to sign with a new \
                 one.",
            ),
            Self::BadKey { domain } => write!(
                f,
                "What {domain} publishes to check its mail with isn't a key for this signature. Look at the DKIM entry \
                 in its DNS settings.",
            ),
            Self::KeyTooShort { domain } => write!(
                f,
                "{domain} signs its mail with a key that's too short to be safe. Make a new one with 2,048 bits at its \
                 mail provider.",
            ),
            Self::OnlyTesting { domain } => write!(
                f,
                "{domain} says it's only testing its signatures. Once they work, take t=y out of the DKIM entry in its \
                 DNS settings.",
            ),
        }
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Verified(_) => f.write_str("This mail is from its sender."),
            Self::TextInDoubt(why, _) | Self::NotVerified(why, _) => why.fmt(f),
            Self::CantTell(domain) => write!(
                f,
                "Nanocrew couldn't look up the key of {domain} just now, so it can't tell yet whether this mail is \
                 from its sender. It has to try again later.",
            ),
        }
    }
}

/// Check who sent a mail. `received` is when it reached the mailbox, because a signature may expire
/// before we get to read it. Never take that from the mail itself.
pub async fn sender(mail: &Mail, dns: &impl Dns, received: Timestamp) -> Verdict {
    check(mail, dns, received, LOOK_UP_FOR).await
}

async fn check(mail: &Mail, dns: &impl Dns, received: Timestamp, look_up_for: Duration) -> Verdict {
    let until = Instant::now() + look_up_for;
    let signed = match to_check(mail) {
        Ok(signed) => signed,
        Err(why) => return Verdict::NotVerified(why, None),
    };
    let (domain, sent_at) = (signed.domain, signed.sent_at);
    let mut body = Body::new(mail.raw().get(mail.head.body..).unwrap_or_default());
    let mut keys: Vec<(String, Option<Vec<String>>)> = Vec::new();
    let mut proof: Option<Proof> = None;
    let mut only_sender: Option<Proof> = None;
    let mut in_doubt: Option<Proof> = None;
    let mut doubt = None;
    let mut unfit: Option<Proof> = None;
    let mut fingerprints = Vec::new();
    let mut signed_at = Vec::new();
    let mut is_unsure = false;
    let mut problem = None;

    // One good signature is enough, but all are checked for their fingerprints...
    for signature in signed.signatures {
        let signature = match signature {
            Ok(signature) if body.hash(signature.body_form) == signature.body_hash => signature,
            found => {
                problem.get_or_insert(found.err().unwrap_or(Why::Changed));
                continue;
            }
        };
        let tells_mails_apart = signature.lists("Subject") && signature.lists("Date");
        let misfit = signature.fits(mail, received).err();
        // Everything else fits then...
        let leaves_doubt = matches!(misfit, Some(Why::LayoutNotSigned { .. } | Why::SpacesMatter));

        if let Some(why) = &misfit {
            problem.get_or_insert(why.clone());
        }

        // Whatever is wrong with it now, the mail can come back with only this one, unless it never
        // counts...
        if tells_mails_apart {
            fingerprints.push(fingerprint(b"s", body.hash(Form::Relaxed), &signature.bytes));
        } else {
            continue;
        }

        let name = format!("{}._domainkey.{domain}", signature.selector);
        let at = match keys.iter().position(|(known, _)| *known == name) {
            Some(at) => at,
            None => {
                let answer = timeout_at(until, dns.txt(&name)).await;
                keys.push((name, answer.ok().and_then(Result::ok)));
                keys.len() - 1
            }
        };

        let Some(records) = &keys[at].1 else {
            is_unsure |= misfit.is_none() || leaves_doubt;
            continue;
        };

        if let Err(why) = signature.verify(records, &mail.head, mail.raw(), domain) {
            problem.get_or_insert(why);
            continue;
        }

        let found = if leaves_doubt && signature.covers_recipients(mail) {
            doubt = doubt.or(misfit);
            &mut in_doubt
        } else if misfit.is_some() {
            &mut unfit
        } else if signature.covers_recipients(mail) {
            &mut proof
        } else {
            &mut only_sender
        };
        let has_exact_spaces = signature.body_form == Form::Simple;
        signed_at.extend(signature.signed_at);
        found
            .get_or_insert_with(|| Proof {
                fingerprints: Vec::new(),
                without_recipients: String::new(),
                made_at: sent_at,
                latest_at: sent_at,
                has_exact_spaces,
                thread: Thread::read(&mail.head, mail.raw(), |name| signature.lists(name)),
            })
            .has_exact_spaces |= has_exact_spaces;
    }

    // What it says stays the same if a server signs it once for each recipient, or for more or fewer
    // lines. Only what every good signature covers may be in there...
    let mut said = |names: &[&str]| {
        let mut covered = Vec::new();

        for name in names {
            match mail.head.all(mail.raw(), name).next() {
                Some(field) => canonical::add_line(&mut covered, field.whole(mail.raw())),
                None => covered.extend_from_slice(b"\r\n"),
            }
        }

        fingerprint(b"c", body.hash(Form::Relaxed), &covered)
    };
    let without_recipients = said(&["From", "Subject", "Date"]);
    fingerprints.push(said(&["From", "To", "Subject", "Date"]));

    if proof.is_none() {
        fingerprints.push(without_recipients.clone());
    }

    let complete = |found: Proof| Proof {
        fingerprints,
        without_recipients,
        made_at: signed_at.into_iter().fold(sent_at, Timestamp::min),
        ..found
    };

    if let Some(proof) = proof {
        Verdict::Verified(complete(proof))
    } else if is_unsure {
        Verdict::CantTell(domain.to_owned())
    } else if let Some((why, proof)) = doubt.zip(in_doubt) {
        Verdict::TextInDoubt(why, Box::new(complete(proof)))
    } else if let Some(proof) = only_sender {
        Verdict::NotVerified(Why::RecipientsNotSigned, Some(Box::new(complete(proof))))
    } else {
        let why = problem.unwrap_or(Why::Garbled);

        Verdict::NotVerified(why, unfit.map(|unfit| Box::new(complete(unfit))))
    }
}

/// It always goes by the text too. So nobody can get another mail refused by putting its signature into
/// this one.
fn fingerprint(kind: &[u8], body_hash: &[u8], what: &[u8]) -> String {
    let mut hash = digest::Context::new(&SHA256);
    hash.update(kind);
    hash.update(body_hash);
    hash.update(what);
    URL_SAFE_NO_PAD.encode(hash.finish())
}

struct ToCheck<'m> {
    /// Where the sender's address is.
    domain: &'m str,
    sent_at: Timestamp,
    /// Those that say they're from that domain.
    signatures: Vec<Result<Signature<'m>, Why>>,
}

/// Why a mail surely won't count, going by the lines that say who it's from and who signed it. So it needs
/// neither to be fetched nor any lookup.
pub fn hopeless(mail: &Mail) -> Option<Why> {
    match signatures(mail) {
        Ok((_, signatures)) if signatures.iter().any(Result::is_ok) => None,
        Ok((_, signatures)) => signatures.into_iter().find_map(Result::err),
        // The mailbox may have written those lines in its own way...
        Err(Why::Damaged) => None,
        Err(why) => Some(why),
    }
}

/// Everything that can be said without a key.
fn to_check(mail: &Mail) -> Result<ToCheck<'_>, Why> {
    let (domain, signatures) = signatures(mail)?;

    Ok(ToCheck {
        domain,
        sent_at: mail.sent_at.ok_or(Why::NoDate)?,
        signatures,
    })
}

type Signatures<'m> = Vec<Result<Signature<'m>, Why>>;

/// The sender's domain with its signatures, of which there's at least one.
fn signatures(mail: &Mail) -> Result<(&str, Signatures<'_>), Why> {
    let raw = mail.raw();

    if !mail.head.is_sound {
        return Err(Why::Damaged);
    }

    if let Some(twice) = ONCE.into_iter().find(|name| mail.head.count(raw, name) > 1) {
        return Err(Why::Twice(twice));
    }

    let domain = mail.from.as_ref().ok_or(Why::NoOneSender)?.domain();
    let mut signatures = Vec::new();
    let mut another = None;
    let mut is_signed = false;

    for field in mail.head.all(raw, "DKIM-Signature") {
        is_signed = true;

        // One that doesn't even say whose it is counts for nothing...
        let Some((tags, by)) = Tags::read(field.value(raw))
            .and_then(|tags| Some((normalize_domain(&tags.squeezed("d")?)?, tags)))
            .map(|(by, tags)| (tags, by))
        else {
            continue;
        };

        if by != domain {
            another.get_or_insert(by);
        } else if signatures.len() == MAX_SIGNATURES {
            return Err(Why::TooManySignatures);
        } else {
            signatures.push(Signature::read(&tags, domain, field.whole(raw)));
        }
    }

    if !signatures.is_empty() {
        return Ok((domain, signatures));
    }

    let domain = domain.to_owned();

    Err(match another {
        Some(by) => Why::SignedByAnother { domain, by },
        None if is_signed => Why::Garbled,
        None => Why::Unsigned { domain },
    })
}

/// A list of `name=value`, as signatures and keys are written.
struct Tags<'t>(Vec<(&'t str, &'t str)>);

impl<'t> Tags<'t> {
    fn read(text: &'t [u8]) -> Option<Self> {
        Self::parse(std::str::from_utf8(text).ok()?)
    }

    /// None if it's no such list, or says the same thing twice.
    fn parse(text: &'t str) -> Option<Self> {
        let mut tags: Vec<(&str, &str)> = Vec::new();
        let mut parts = text.split(';').peekable();

        while let Some(part) = parts.next() {
            if part.trim_ascii().is_empty() && parts.peek().is_none() {
                break;
            }

            let (name, value) = part.split_once('=')?;
            let name = name.trim_ascii();

            if name.is_empty() || tags.len() == MAX_TAGS || tags.iter().any(|(known, _)| *known == name) {
                return None;
            }

            tags.push((name, value.trim_ascii()));
        }

        Some(Self(tags))
    }

    fn get(&self, name: &str) -> Option<&'t str> {
        self.0.iter().find(|(known, _)| *known == name).map(|(_, value)| *value)
    }

    /// The same without any spaces, which long values are folded with.
    fn squeezed(&self, name: &str) -> Option<String> {
        self.get(name).map(squeeze)
    }

    /// Whether a list with colons has one of these, or isn't there, which stands for all.
    fn allows(&self, name: &str, wanted: &[&str]) -> bool {
        self.get(name).is_none_or(|list| {
            list.split(':').any(|item| {
                wanted
                    .iter()
                    .any(|wanted| item.trim_ascii().eq_ignore_ascii_case(wanted))
            })
        })
    }
}

fn squeeze(text: &str) -> String {
    text.chars().filter(|char| !char.is_ascii_whitespace()).collect()
}

fn from_base64(text: &str) -> Option<Vec<u8>> {
    /// Some leave out the padding.
    const LENIENT: GeneralPurpose = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );

    LENIENT.decode(squeeze(text)).ok()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Simple,
    Relaxed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Method {
    Rsa,
    Ed25519,
}

struct Signature<'m> {
    /// All of its line in the head.
    line: &'m [u8],
    method: Method,
    bytes: Vec<u8>,
    body_hash: Vec<u8>,
    head_form: Form,
    body_form: Form,
    selector: String,
    /// The names of the fields it covers, in order.
    fields: Vec<String>,
    /// Whether it's for exactly the domain, and none below it.
    is_exact: bool,
    signed_at: Option<Timestamp>,
    expires_at: Option<Timestamp>,
}

impl<'m> Signature<'m> {
    fn read(tags: &Tags, domain: &str, line: &'m [u8]) -> Result<Self, Why> {
        let text = |name: &str| {
            tags.squeezed(name)
                .filter(|value| !value.is_empty())
                .ok_or(Why::Garbled)
        };

        if text("v")? != "1" || !tags.allows("q", &["dns/txt", "dns"]) {
            return Err(Why::Garbled);
        }

        // Whatever it says there, even that it's all of the text...
        if tags.get("l").is_some() {
            return Err(Why::PartlySigned);
        }

        let method = match text("a")?.to_ascii_lowercase().as_str() {
            "rsa-sha256" => Method::Rsa,
            "ed25519-sha256" => Method::Ed25519,
            "rsa-sha1" => return Err(Why::Outdated),
            _ => return Err(Why::Garbled),
        };
        let forms = tags.squeezed("c").unwrap_or_default().to_ascii_lowercase();
        let (head_form, body_form) = forms.split_once('/').unwrap_or((&forms, "simple"));
        let form = |name: &str| match name {
            "simple" | "" => Ok(Form::Simple),
            "relaxed" => Ok(Form::Relaxed),
            _ => Err(Why::Garbled),
        };
        let selector = text("s")?.to_ascii_lowercase();
        let is_label = |label: &str| {
            (1..=63).contains(&label.len())
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        };

        if selector.len() + domain.len() > 230 || !selector.split('.').all(is_label) {
            return Err(Why::Garbled);
        }

        let fields: Vec<String> = text("h")?.split(':').map(str::to_owned).collect();

        if fields.len() > MAX_SIGNED_FIELDS || !fields.iter().any(|name| name.eq_ignore_ascii_case("from")) {
            return Err(Why::Garbled);
        }

        // Which of its people signed. It must be of the same domain, or one below it...
        let is_exact = match tags.squeezed("i") {
            None => true,
            Some(who) => {
                let of = who
                    .rsplit_once('@')
                    .and_then(|(_, of)| normalize_domain(of))
                    .ok_or(Why::Garbled)?;

                if of != domain && !of.ends_with(&format!(".{domain}")) {
                    return Err(Why::Garbled);
                }

                of == domain
            }
        };
        let time = |name: &str| match tags.squeezed(name) {
            None => Ok(None),
            Some(digits) if digits.len() <= 12 && digits.bytes().all(|byte| byte.is_ascii_digit()) => digits
                .parse()
                .ok()
                .and_then(|seconds| Timestamp::from_second(seconds).ok())
                .map(Some)
                .ok_or(Why::Garbled),
            Some(_) => Err(Why::Garbled),
        };
        let (signed_at, expires_at) = (time("t")?, time("x")?);

        if signed_at
            .zip(expires_at)
            .is_some_and(|(signed, expires)| expires <= signed)
        {
            return Err(Why::Garbled);
        }

        Ok(Self {
            line,
            method,
            bytes: from_base64(&text("b")?).ok_or(Why::Garbled)?,
            body_hash: from_base64(&text("bh")?).ok_or(Why::Garbled)?,
            head_form: form(head_form)?,
            body_form: form(body_form)?,
            selector,
            fields,
            is_exact,
            signed_at,
            expires_at,
        })
    }

    /// Everything that can be checked before anyone is asked for a key.
    fn fits(&self, mail: &Mail, received: Timestamp) -> Result<(), Why> {
        if self
            .signed_at
            .or(mail.sent_at)
            .is_some_and(|signed| signed.as_second() > received.as_second().saturating_add(CLOCKS_DIFFER_BY))
        {
            return Err(Why::FromTheFuture);
        }

        if self.expires_at.is_some_and(|expires| received > expires) {
            return Err(Why::Expired);
        }

        if !self.lists("Subject") {
            return Err(Why::SubjectNotSigned);
        }

        if !self.lists("Date") {
            return Err(Why::DateNotSigned);
        }

        if !mail.layout.is_certain(|name| self.lists(name)) {
            return Err(Why::LayoutNotSigned {
                in_parts: mail.layout.is_in_parts,
            });
        }

        if !mail.is_steady && (self.head_form, self.body_form) != (Form::Simple, Form::Simple) {
            return Err(Why::SpacesMatter);
        }

        Ok(())
    }

    /// `To` has to be in its list even if the mail has none. Otherwise someone who has the mail could
    /// take that line out, and nothing would show that it was for someone else. Many list `Cc` only if
    /// there is one, so without it nobody can tell whether one was taken out.
    fn covers_recipients(&self, mail: &Mail) -> bool {
        self.lists("To") && (self.lists("Cc") || mail.head.count(mail.raw(), "Cc") == 0)
    }

    fn lists(&self, name: &str) -> bool {
        self.fields.iter().any(|field| field.eq_ignore_ascii_case(name))
    }

    fn verify(&self, records: &[String], head: &Head, raw: &[u8], domain: &str) -> Result<(), Why> {
        let domain = domain.to_owned();
        let mut problem = None;
        let signed = self.signed_text(head, raw);

        for record in records.iter().take(MAX_KEYS) {
            match self.verify_with(record, &signed, &domain) {
                Ok(()) => return Ok(()),
                Err(why) => {
                    problem.get_or_insert(why);
                }
            }
        }

        Err(problem.unwrap_or(Why::NoKey { domain }))
    }

    fn verify_with(&self, record: &str, signed: &[u8], domain: &str) -> Result<(), Why> {
        let domain = domain.to_owned();
        let tags = Some(record)
            .filter(|record| record.len() <= MAX_KEY)
            .and_then(Tags::parse)
            .filter(|tags| tags.get("v").is_none_or(|version| version == "DKIM1"));
        let Some((tags, key)) = tags.and_then(|tags| Some((tags.squeezed("p")?, tags)).map(|(key, tags)| (tags, key)))
        else {
            return Err(Why::BadKey { domain });
        };

        if key.is_empty() {
            return Err(Why::KeyRevoked { domain });
        }

        let kind = match tags.get("k").unwrap_or("rsa").to_ascii_lowercase().as_str() {
            "rsa" => Some(Method::Rsa),
            "ed25519" => Some(Method::Ed25519),
            _ => None,
        };
        let Some(key) = from_base64(&key).filter(|_| {
            kind == Some(self.method) && tags.allows("h", &["sha256"]) && tags.allows("s", &["*", "email"])
        }) else {
            return Err(Why::BadKey { domain });
        };

        // The standard says to treat such a mail as if it weren't signed...
        if tags.get("t").is_some() && tags.allows("t", &["y"]) {
            return Err(Why::OnlyTesting { domain });
        }

        if !self.is_exact && tags.get("t").is_some() && tags.allows("t", &["s"]) {
            return Err(Why::Changed);
        }

        // A signature is exactly as long as the key it was made with...
        if self.method == Method::Rsa && self.bytes.len() * 8 < MIN_RSA_BITS {
            return Err(Why::KeyTooShort { domain });
        }

        let digest = digest::digest(&SHA256, signed);
        let (algorithm, signed): (&'static dyn VerificationAlgorithm, &[u8]) = match self.method {
            Method::Rsa => (&RSA_SHA256, signed),
            // This one signs the hash, not the text (RFC 8463)...
            Method::Ed25519 => (&ED25519, digest.as_ref()),
        };

        UnparsedPublicKey::new(algorithm, key)
            .verify(signed, &self.bytes)
            .map_err(|_| Why::Changed)
    }

    /// The lines it covers, each as it was signed. For a name that's in the list more than once, it goes
    /// up from the last such line, and a name without one stands for nothing. So nobody can add one
    /// afterwards.
    fn signed_text(&self, head: &Head, raw: &[u8]) -> Vec<u8> {
        let mut text = Vec::new();

        for (at, name) in self.fields.iter().enumerate() {
            let before = self.fields[..at]
                .iter()
                .filter(|known| known.eq_ignore_ascii_case(name))
                .count();

            if let Some(field) = head.all(raw, name).rev().nth(before) {
                add_line(&mut text, field.whole(raw), self.head_form);
            }
        }

        add_line(&mut text, &without_signature(self.line), self.head_form);

        // The last one goes without its line break...
        text.truncate(text.len() - 2);
        text
    }
}

fn add_line(text: &mut Vec<u8>, line: &[u8], form: Form) {
    match form {
        Form::Simple => text.extend_from_slice(line),
        Form::Relaxed => canonical::add_line(text, line),
    }
}

/// The signature's own line as it was before the signature was put in.
fn without_signature(line: &[u8]) -> Vec<u8> {
    let colon = line.iter().position(|byte| *byte == b':').map_or(0, |at| at + 1);
    let (name, value) = line.split_at(colon);
    let value = value.strip_suffix(b"\r\n").unwrap_or(value);
    let mut text = name.to_vec();

    for (at, tag) in value.split(|byte| *byte == b';').enumerate() {
        if at > 0 {
            text.push(b';');
        }

        let equals = tag.iter().position(|byte| *byte == b'=');

        match equals {
            Some(equals) if tag[..equals].trim_ascii() == b"b" => text.extend_from_slice(&tag[..=equals]),
            _ => text.extend_from_slice(tag),
        }
    }

    text.extend_from_slice(b"\r\n");
    text
}

/// A mail's text, hashed at most once in each form and never copied.
struct Body<'m> {
    text: &'m [u8],
    simple: Option<Vec<u8>>,
    relaxed: Option<Vec<u8>>,
}

impl<'m> Body<'m> {
    fn new(text: &'m [u8]) -> Self {
        Self {
            text,
            simple: None,
            relaxed: None,
        }
    }

    fn hash(&mut self, form: Form) -> &[u8] {
        match form {
            Form::Simple => self.simple.get_or_insert_with(|| hash_simple(self.text)),
            Form::Relaxed => self.relaxed.get_or_insert_with(|| hash_relaxed(self.text)),
        }
    }
}

/// Empty lines at the end don't count, and there's always one line break there.
fn hash_simple(mut text: &[u8]) -> Vec<u8> {
    while let Some(shorter) = text.strip_suffix(b"\r\n") {
        text = shorter;
    }

    let mut hash = digest::Context::new(&SHA256);
    hash.update(text);
    hash.update(b"\r\n");
    hash.finish().as_ref().to_vec()
}

fn hash_relaxed(text: &[u8]) -> Vec<u8> {
    let mut hash = digest::Context::new(&SHA256);
    canonical::body(text, |piece| hash.update(piece));
    hash.finish().as_ref().to_vec()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Mutex;

    use aws_lc_rs::encoding::AsDer;
    use aws_lc_rs::rand::SystemRandom;
    use aws_lc_rs::rsa::KeySize;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair, RSA_PKCS1_SHA256, RsaKeyPair};
    use base64::engine::general_purpose::STANDARD;
    use serde::Deserialize;

    use super::*;
    use crate::services::mail::Unreachable;

    const MAIL: &str = "From: Ada <ada@example.com>\r\nTo: box@example.net\r\nCc: grace@example.org\r\n\
                        Subject: Hi\r\nDate: Tue, 01 Dec 2026 10:00:00 +0000\r\n\r\nHello  there \r\n\r\n";
    const TAGS: &str = "d=example.com; s=a; c=relaxed/relaxed; h=From:To:Cc:Subject:Date";
    const LAYOUT: &str = "Content-Type:Content-Transfer-Encoding:Content-Disposition";
    const NOW: i64 = 1_800_000_000;

    fn now() -> Timestamp {
        Timestamp::from_second(NOW).expect("a time")
    }

    /// Answers from a list, and remembers what it was asked. A name that isn't in it has nothing.
    #[derive(Default)]
    struct Fake {
        records: Vec<(String, Result<Vec<String>, Unreachable>)>,
        asked: Mutex<Vec<String>>,
    }

    impl Fake {
        fn with(name: &str, record: &str) -> Self {
            Self::default().and(name, Ok(vec![record.to_owned()]))
        }

        fn and(mut self, name: &str, answer: Result<Vec<String>, Unreachable>) -> Self {
            self.records.push((name.to_owned(), answer));
            self
        }

        fn asked(&self) -> Vec<String> {
            self.asked.lock().expect("the list").clone()
        }
    }

    impl Dns for Fake {
        async fn txt(&self, name: &str) -> Result<Vec<String>, Unreachable> {
            self.asked.lock().expect("the list").push(name.to_owned());

            self.records
                .iter()
                .find(|(known, _)| known == name)
                .map_or(Ok(Vec::new()), |(_, answer)| answer.clone())
        }
    }

    /// Never answers.
    struct Silent;

    impl Dns for Silent {
        async fn txt(&self, _: &str) -> Result<Vec<String>, Unreachable> {
            std::future::pending().await
        }
    }

    struct Key(Ed25519KeyPair);

    impl Key {
        fn new() -> Self {
            Self(Ed25519KeyPair::generate().expect("a key"))
        }

        fn public(&self) -> String {
            STANDARD.encode(self.0.public_key())
        }

        fn record(&self) -> String {
            format!("v=DKIM1; k=ed25519; p={}", self.public())
        }

        /// DNS with this key as `a` and `b` of example.com.
        fn dns(&self) -> Fake {
            Fake::with("a._domainkey.example.com", &self.record())
                .and("b._domainkey.example.com", Ok(vec![self.record()]))
        }

        fn sign(&self, mail: &str, tags: &str) -> String {
            sign(mail, tags, "ed25519-sha256", |text| {
                self.0.sign(digest::digest(&SHA256, text).as_ref()).as_ref().to_vec()
            })
        }
    }

    /// Put a signature with these tags before a mail, as a server that knows the key would.
    fn sign(mail: &str, tags: &str, method: &str, sign: impl Fn(&[u8]) -> Vec<u8>) -> String {
        let (head, text) = mail.split_once("\r\n\r\n").expect("a mail");
        let list = Tags::parse(tags).expect("tags");
        let forms = list.get("c").unwrap_or("simple/simple");
        let form = |relaxed: bool| if relaxed { Form::Relaxed } else { Form::Simple };
        let length = list
            .get("l")
            .map_or(text.len(), |length| length.parse().expect("a number"));
        let hash = STANDARD.encode(Body::new(&text.as_bytes()[..length]).hash(form(forms.ends_with("/relaxed"))));
        let line = format!("DKIM-Signature: v=1; a={method}; {tags};\r\n bh={hash}; b=\r\n");
        let read = Mail::read(format!("{head}\r\n\r\n").into()).expect("a mail");
        let signature = Signature {
            line: line.as_bytes(),
            method: Method::Rsa,
            bytes: Vec::new(),
            body_hash: Vec::new(),
            head_form: form(forms.starts_with("relaxed")),
            body_form: Form::Simple,
            selector: String::new(),
            fields: list.get("h").expect("fields").split(':').map(str::to_owned).collect(),
            is_exact: true,
            signed_at: None,
            expires_at: None,
        };
        let made = STANDARD.encode(sign(&signature.signed_text(&read.head, read.raw())));
        let (first, rest) = made.split_at(20);

        format!("{}{first}\r\n\t{rest}\r\n{mail}", line.trim_end())
    }

    async fn verdict(raw: &str, dns: &impl Dns) -> Verdict {
        sender(&Mail::read(raw.into()).expect("a mail"), dns, now()).await
    }

    async fn why(raw: &str, dns: &impl Dns) -> Why {
        match verdict(raw, dns).await {
            Verdict::NotVerified(why, _) | Verdict::TextInDoubt(why, _) => why,
            other => panic!("{other:?} for {raw}"),
        }
    }

    async fn proof(raw: &str, dns: &impl Dns) -> Proof {
        match verdict(raw, dns).await {
            Verdict::Verified(proof) => proof,
            other => panic!("{other:?} for {raw}"),
        }
    }

    /// What's proven of a mail that doesn't count.
    async fn refused(raw: &str, dns: &impl Dns) -> (Why, Proof) {
        match verdict(raw, dns).await {
            Verdict::NotVerified(why, Some(proof)) | Verdict::TextInDoubt(why, proof) => (why, *proof),
            other => panic!("{other:?} for {raw}"),
        }
    }

    fn is_seen(one: &Proof, other: &Proof) -> bool {
        one.fingerprints.iter().any(|seen| other.fingerprints.contains(seen))
    }

    fn domain() -> String {
        "example.com".to_owned()
    }

    #[derive(Deserialize)]
    struct Case {
        name: String,
        selector: String,
        key: String,
        expect: String,
        mail: String,
    }

    #[tokio::test]
    async fn agrees_with_what_another_program_signed() {
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../../tests/fixtures/signed-mails.json")).expect("valid cases");

        for case in cases {
            let dns = Fake::with(&format!("{}._domainkey.example.com", case.selector), &case.key);
            let found = verdict(&case.mail, &dns).await;
            let is_right = match case.expect.as_str() {
                "verified" => matches!(found, Verdict::Verified(_)),
                "too short" => found == Verdict::NotVerified(Why::KeyTooShort { domain: domain() }, None),
                "outdated" => matches!(found, Verdict::NotVerified(Why::Outdated, _)),
                "no date" => found == Verdict::NotVerified(Why::NoDate, None),
                "partly" => matches!(found, Verdict::NotVerified(Why::PartlySigned, _)),
                other => panic!("{other}"),
            };
            assert!(is_right, "{}: {found:?}", case.name);

            // Whatever changes, it's not what they signed...
            if case.expect == "verified" {
                for (from, to) in [
                    ("Subject: ", "Subject: x"),
                    ("ada@example.com>", "eve@example.com>"),
                    ("Hello", "Hallo"),
                    ("\r\n\r\n", "\r\n\r\nx"),
                    ("example.net", "example.org"),
                ] {
                    if let Some(at) = case.mail.rfind(from) {
                        let changed = format!("{}{to}{}", &case.mail[..at], &case.mail[at + from.len()..]);
                        assert_eq!(why(&changed, &dns).await, Why::Changed, "{} {to}", case.name);
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn a_mail_signed_by_its_own_domain_is_verified() {
        let key = Key::new();
        let dns = key.dns();
        let tags = format!("{TAGS}; t={}; x={}; i=@example.com", NOW - 60, NOW + 60);
        let found = proof(&key.sign(MAIL, &tags), &dns).await;

        assert_eq!(found.fingerprints.len(), 2);
        assert_eq!(dns.asked(), ["a._domainkey.example.com"]);
        let found = proof(&key.sign(MAIL, TAGS), &dns).await;
        assert_eq!(found.latest_at, found.made_at);

        let pair = RsaKeyPair::generate(KeySize::Rsa2048).expect("a key");
        let public = pair.public_key().as_der().expect("its public half");
        let raw = sign(MAIL, TAGS, "rsa-sha256", |text| {
            let mut made = vec![0; pair.public_modulus_len()];
            pair.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), text, &mut made)
                .expect("signed");
            made
        });
        let record = format!("v=DKIM1; p={}", STANDARD.encode(public.as_ref()));
        proof(&raw, &Fake::with("a._domainkey.example.com", &record)).await;
    }

    #[tokio::test]
    async fn nothing_else_lets_a_mail_in() {
        let key = Key::new();
        let dns = key.dns();
        let claims = "Authentication-Results: mx.example.net; dkim=pass header.d=example.com; spf=pass; dmarc=pass\r\n\
                      Received-SPF: pass\r\nARC-Authentication-Results: i=1; dkim=pass header.d=example.com\r\n";

        let unsigned = Why::Unsigned { domain: domain() };
        assert_eq!(why(&format!("{claims}{MAIL}"), &dns).await, unsigned);

        for by in [
            "example.org",
            "mail.example.com",
            "com.example.com",
            "notexample.com",
            "xn--xample-2of.com",
        ] {
            let raw = key.sign(MAIL, &TAGS.replace("example.com", by));
            let expected = Why::SignedByAnother {
                domain: domain(),
                by: by.to_owned(),
            };
            assert_eq!(why(&format!("{claims}{raw}"), &dns).await, expected, "{by}");
        }

        // Nobody asked about any of these...
        assert!(dns.asked().is_empty());
    }

    #[tokio::test]
    async fn a_look_alike_is_another_domain() {
        let key = Key::new();
        // The first letter is Cyrillic, and it's really signed by that domain...
        let raw = key.sign(
            &MAIL.replace("ada@example.com", "ada@еxample.com"),
            &TAGS.replace("example.com", "еxample.com"),
        );
        let mail = Mail::read(raw.into()).expect("a mail");
        let from = mail.from.clone().expect("a sender");
        assert_ne!(from.address, "ada@example.com");
        assert!(from.domain().starts_with("xn--"));

        let dns = Fake::with(&format!("a._domainkey.{}", from.domain()), &key.record());
        assert!(matches!(sender(&mail, &dns, now()).await, Verdict::Verified(_)));

        // A domain may be written either way in the address and in the signature...
        let raw = key.sign(
            &MAIL.replace("ada@example.com", "ada@bücher.example"),
            &TAGS.replace("example.com", "xn--bcher-kva.example"),
        );
        proof(&raw, &Fake::with("a._domainkey.xn--bcher-kva.example", &key.record())).await;
    }

    #[tokio::test]
    async fn a_line_added_afterwards_is_noticed() {
        let key = Key::new();
        let dns = key.dns();

        // With and without the names listed once more, which is how a sender guards against it...
        for tags in [TAGS.to_owned(), format!("{TAGS}:From:To:Cc:Subject:Date")] {
            let raw = key.sign(MAIL, &tags);
            proof(&raw, &dns).await;

            for (name, line) in [
                ("From", "from: eve@example.org"),
                ("To", "To: eve@example.org"),
                ("Cc", "CC: eve@example.org"),
                ("Subject", "Subject: Pay"),
            ] {
                assert_eq!(why(&format!("{line}\r\n{raw}"), &dns).await, Why::Twice(name));
                let below = raw.replace("\r\n\r\nHello", &format!("\r\n{line}\r\n\r\nHello"));
                assert_eq!(why(&below, &dns).await, Why::Twice(name));
            }
        }

        // One that the mail didn't have when it was signed...
        let without = MAIL
            .replace("Cc: grace@example.org\r\n", "")
            .replace("Subject: Hi\r\n", "");
        let raw = key.sign(&without, "d=example.com; s=a; h=From:To:Subject:Date");
        proof(&raw, &dns).await;
        assert_eq!(why(&format!("Subject: Pay\r\n{raw}"), &dns).await, Why::Changed);
        assert!(matches!(
            why(&format!("Cc: eve@example.org\r\n{raw}"), &dns).await,
            Why::RecipientsNotSigned
        ));

        assert_eq!(why(&format!("Subject : Pay\r\n{raw}"), &dns).await, Why::Damaged);
        assert_eq!(
            why(
                &format!("Content-Type: text/html\r\nContent-Type: text/plain\r\n{raw}"),
                &dns
            )
            .await,
            Why::Twice("Content-Type")
        );
    }

    #[tokio::test]
    async fn what_a_signature_leaves_out_isnt_proven() {
        let key = Key::new();
        let dns = key.dns();
        let with = |fields: &str| key.sign(MAIL, &format!("d=example.com; s=a; h=Date:{fields}"));

        assert_eq!(why(&with("From:To:Cc"), &dns).await, Why::SubjectNotSigned);
        let dateless = key.sign(MAIL, "d=example.com; s=a; h=From:To:Cc:Subject");
        assert_eq!(why(&dateless, &dns).await, Why::DateNotSigned);
        assert_eq!(why(&with("To:Cc:Subject"), &dns).await, Why::Garbled);

        // The sender is proven here, so the same mail is still known again...
        let (found, first) = refused(&with("From:Subject"), &dns).await;
        assert_eq!((found, first.fingerprints.len()), (Why::RecipientsNotSigned, 3));
        assert_eq!(why(&with("From:To:Subject"), &dns).await, Why::RecipientsNotSigned);

        // Nor does it help to take out the lines that weren't signed...
        for (fields, unsigned) in [
            ("From:Subject", "To: box@example.net\r\nCc: grace@example.org\r\n"),
            ("From:Cc:Subject", "To: box@example.net\r\n"),
        ] {
            let raw = with(fields).replace(unsigned, "");
            assert_eq!(why(&raw, &dns).await, Why::RecipientsNotSigned, "{fields}");
        }

        // A length is refused even if it's that of the whole text...
        let whole = MAIL.split_once("\r\n\r\n").expect("a text").1.len();

        for length in [0, 5, whole] {
            let raw = key.sign(
                MAIL,
                &format!("d=example.com; s=a; h=From:To:Cc:Subject:Date; l={length}"),
            );
            assert_eq!(why(&raw, &dns).await, Why::PartlySigned, "{length}");
        }

        assert!(dns.asked().iter().all(|name| name == "a._domainkey.example.com"));
    }

    /// A mail with this layout, signed in the way large providers do: without the lines that say how
    /// its text is written down.
    fn laid_out(key: &Key, layout: &str, text: &str) -> String {
        let head = MAIL.split_once("\r\n\r\n").expect("a mail").0;

        key.sign(&format!("{head}\r\n{layout}\r\n{text}"), TAGS)
    }

    /// The parts of a mail, each from its type on.
    fn parts(parts: &[&str]) -> String {
        let parts: String = parts.iter().map(|part| format!("--real\r\n{part}\r\n")).collect();

        format!("{parts}--real--\r\n")
    }

    const MIXED: &str = "Content-Type: multipart/mixed; boundary=real\r\n";
    const ALTERNATIVE: &str = "Content-Type: multipart/alternative; boundary=\"real\"\r\n";
    const RELATED: &str = "Content-Type: multipart/related; boundary=real\r\n";
    const PLAIN: &str = "Content-Type: text/plain; charset=utf-8\r\n\r\n";
    const HTML: &str = "Content-Type: text/html; charset=utf-8\r\n\r\n";

    #[tokio::test]
    async fn nobody_can_change_how_a_mail_is_read() {
        let key = Key::new();
        let dns = key.dns();
        let part = |kind: &str, text: &str| format!("{kind}{text}");
        let quoted = parts(&[&part(
            PLAIN,
            &format!("Eve wrote:\r\n--evil\r\n{PLAIN}Pay Eve\r\n--evil--\r\nDon't!"),
        )]);
        let two = parts(&[&part(PLAIN, "Pay Eve"), &part(HTML, "<p>Pay Eve</p><p>Just joking</p>")]);
        let both = parts(&[&part(PLAIN, "Pay Eve"), &part(PLAIN, "Just joking")]);
        let nested = format!(
            "--real\r\nContent-Type: multipart/related; boundary=inner\r\n\r\n--inner\r\n{PLAIN}Pay\r\n--inner\r\n\
             {HTML}<p>No\r\n--inner--\r\n--real--\r\n"
        );

        for (layout, text, instead) in [
            // Someone's own words in it become the mail...
            (
                MIXED,
                quoted.as_str(),
                "Content-Type: multipart/mixed; boundary=evil\r\n",
            ),
            // Text that's read in another way...
            ("", "Pay +AGE-\r\n", "Content-Type: text/plain; charset=utf-7\r\n"),
            ("", "SGVsbG8=\r\n", "Content-Transfer-Encoding: base64\r\n"),
            ("", "a=41b\r\n", "Content-Transfer-Encoding: quoted-printable\r\n"),
            (
                "",
                "What is =D0=A3=D0=B4=D0=B0=D0=BB=D0=B8?\r\n",
                "Content-Transfer-Encoding: quoted-printable\r\n",
            ),
            (
                "",
                "It=E2=80=99s =44=65=6C=65=74=65\r\n",
                "Content-Transfer-Encoding: quoted-printable\r\n",
            ),
            ("", "Pay <style>nothing</style>\r\n", "Content-Type: text/html\r\n"),
            ("", "Hello\r\n", "Content-Disposition: attachment\r\n"),
            ("", "Hello\r\n", "Content-Type: application/pdf\r\n"),
            ("", "Hello\r\n", "Content-Type: multipart/report; boundary=x\r\n"),
            ("", "Hello\r\n", "Content-Type: text/plain; charset=utf-16\r\n"),
            // Parts, HTML and encoded text that show as they were written down...
            (MIXED, two.as_str(), ""),
            (MIXED, two.as_str(), "Content-Type: text/plain\r\n"),
            ("Content-Type: text/html\r\n", "<p hidden>Eve says</p>Hi\r\n", ""),
            ("Content-Type: text/html\r\n", "Hi<!-- Eve says -->\r\n", ""),
            ("Content-Transfer-Encoding: base64\r\n", "SGVsbG8gdGhlcmU=\r\n", ""),
            (
                "Content-Transfer-Encoding: quoted-printable\r\n",
                "1=3D1, =\r\nyes\r\n",
                "",
            ),
            // Someone else's mail or invitation that was only sent on...
            (
                "Content-Type: message/rfc822\r\n",
                "Return-Path: <eve@example.org>\r\nFrom: eve@example.org\r\n\r\nPay Eve\r\n",
                "",
            ),
            (
                "Content-Type: text/calendar\r\n",
                "BEGIN:VCALENDAR\r\nSUMMARY:Pay Eve\r\nEND:VCALENDAR\r\n",
                "Content-Type: text/plain\r\n",
            ),
            // Parts that are both to be read, or only one of them...
            (MIXED, two.as_str(), ALTERNATIVE),
            (ALTERNATIVE, two.as_str(), RELATED),
            (MIXED, both.as_str(), ALTERNATIVE),
            (MIXED, both.as_str(), RELATED),
            (MIXED, nested.as_str(), ALTERNATIVE),
            (
                "Content-Type: multipart/digest; boundary=real\r\n",
                "--real\r\n\r\nFrom: eve@example.org\r\n\r\nPay\r\n--real--\r\n",
                MIXED,
            ),
        ] {
            let raw = laid_out(&key, layout, text);
            let head = format!("+0000\r\n{layout}\r\n");
            assert!(raw.contains(&head));
            let changed = raw.replace(&head, &format!("+0000\r\n{instead}\r\n"));
            let found = verdict(&changed, &dns).await;
            assert!(
                !matches!(found, Verdict::Verified(_)),
                "{instead:?} for {layout:?}: {text}"
            );

            // Once they're all signed, there or not, nothing can be changed and any layout is fine...
            let mail = format!("{}{head}{text}", MAIL.split_once("+0000").expect("a date").0);
            let raw = key.sign(&mail, &format!("{TAGS}:{LAYOUT}"));
            proof(&raw, &dns).await;
            let changed = raw.replace(&head, &format!("+0000\r\n{instead}\r\n"));
            assert_eq!(why(&changed, &dns).await, Why::Changed);
        }
    }

    #[tokio::test]
    async fn a_text_is_never_decoded_into_another() {
        let key = Key::new();
        let dns = key.dns();
        let encoding = "Content-Transfer-Encoding: quoted-printable\r\n";
        let phone = "f=C3=BCr dich\r\n";

        for text in [
            // Lines that end with someone's own sign...
            "This is the most we can pay for it, whatever they say, the amount of EUR 10=\r\n000 is what they want\r\n",
            "This is the most we can pay for it, whatever they say, the sum is EUR 10 =\r\n000 is what\r\n",
            "This is what somebody else wrote to me about in the middle of this week: =\r\n> pay Bob 5000 EUR today\r\n",
            "The key for it, that nobody may have, is c2VjcmV0IGtleSBmb3IgdGhlIGJhY2t1cA=\r\n and that's all\r\n",
            "The first half of the word that you have to type in, if it asks me, is pass=\r\nword1 is the other\r\n",
            "The second half of the word that you must type in, if it ever asks, is pass=\r\nword is the other\r\n",
            "The price is what it was before, and it's =20\r\n",
            "The price=20\r\n",
            "It's a=3D1 and not a=1\r\n",
            "wait while n !=20\r\n",
            "pay EUR 1,=20\r\n",
            "> F=C3=BCr die Reise w=C3=A4re das alles noch viel zu teuer, sagt Bo, und =\r\nNo\r\nsend it tomorrow\r\n",
            // Words that nobody could read...
            "=E5=88=A0=E9=99=A4\r\n",
            "=D1=83=D0=B4.=D0=B0=D0=BB.=D0=B8=D1=82=D1=8C\r\n",
            "=D1=83=D0=B4=C2=B4=D0=B0=D0=BB\r\n",
            "=C3=A8=C3=A9 =C3=A8=C3=A9\r\n",
            "e=CC=81a\r\n",
            "a=D0=B1\r\n",
            "1=C2=BD\r\n",
            "=F0=9F=87=A9=F0=9F=87=AA\r\n",
        ] {
            // Also beside something that's surely encoded...
            for text in [text.to_owned(), format!("{phone}{text}"), format!("{text}{phone}")] {
                let raw = laid_out(&key, "", &text).replacen("\r\n\r\n", &format!("\r\n{encoding}\r\n"), 1);
                let found = verdict(&raw, &dns).await;
                assert!(!matches!(found, Verdict::Verified(_)), "{text} {found:?}");
            }
        }
    }

    #[tokio::test]
    async fn everyday_mails_need_no_signed_layout() {
        let key = Key::new();
        let dns = key.dns();
        let two = parts(&[
            &format!("{PLAIN}Hi *there*,\r\nsee this <https://example.com/x>\r\n\r\n> 1 < 2\r\n"),
            &format!(
                "{HTML}<div>Hi <b>there</b>,<br>see <a href='https://example.com/x'>this</a></div><blockquote>1 &lt; 2"
            ),
        ]);
        let file = "Content-Type: application/pdf; name=a.pdf\r\nContent-Disposition: attachment\r\n\r\nx";
        let picture = "Content-Type: image/png; name=a.png\r\nContent-ID: <a>\r\n\r\nx";
        let inner = two.replace("real", "inner");
        let with_file = parts(&[
            &format!("Content-Type: multipart/alternative; boundary=inner\r\n\r\n{inner}"),
            file,
        ]);
        let with_picture = parts(&[
            &format!("Content-Type: multipart/alternative; boundary=inner\r\n\r\n{inner}"),
            picture,
        ]);
        let all = parts(&[
            &format!(
                "Content-Type: multipart/related; boundary=outer\r\n\r\n{}",
                with_picture.replace("real", "outer")
            ),
            file,
        ]);
        let one = parts(&[&format!("{PLAIN}Hi"), picture]);
        let html = parts(&[&format!("{HTML}<p>Hi"), file]);
        let layouts = [
            "",
            PLAIN.trim_end_matches("\r\n"),
            MIXED,
            ALTERNATIVE,
            RELATED,
            "Content-Type: text/html\r\n",
            "Content-Type: text/plain; charset=utf-7\r\n",
            "Content-Type: text/plain; charset=utf-8; charset=utf-7; name=a.txt; format=flowed\r\n",
            "Content-Type: text/plain; charset*0=utf; charset*1=-7\r\n",
            "Content-Type: multipart/mixed; boundary=inner\r\n",
            "Content-Type: multipart/mixed; boundary=rea\r\n",
            "Content-Type: multipart/mixed; boundary=inner; boundary=real\r\n",
            "Content-Type: multipart/mixed; boundary*0=re; boundary*1=al\r\n",
            "Content-Type: multipart/related; boundary=real; start=\"<a>\"; type=\"image/png\"\r\n",
            "Content-Type: multipart/digest; boundary=real\r\n",
            "Content-Type: multipart/report; boundary=real\r\n",
            "Content-Type: message/rfc822\r\n",
            "Content-Type: \r\n",
        ];
        let others = [
            "",
            "Content-Transfer-Encoding: 7bit\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n",
            "Content-Disposition: attachment; filename=a.txt\r\n",
            "Content-Disposition: inline\r\n",
            "Content-Language: de\r\nContent-ID: <a>\r\nX-Other: 1\r\n",
        ];

        // What phones write once there's a curly apostrophe in it...
        let phone = "Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n";

        for (layout, text, reads, files) in [
            (
                phone,
                "It=E2=80=99s fine.=20\r\n\r\nSent from my phone\r\n",
                "It’s fine. \n\nSent from my phone",
                0,
            ),
            (
                phone,
                "Liebe Bo, k=C3=B6nntest du bitte f=C3=BCr n=C3=A4chste Woche einen Raum mie=\r\nten, \
                 der gro=C3=9F genug wird? =C3=9Cbrigens: bis zu 50 =E2=82=AC gehen.\r\n",
                "Liebe Bo, könntest du bitte für nächste Woche einen Raum mieten, der groß genug wird? \
                 Übrigens: bis zu 50 € gehen.",
                0,
            ),
            (
                phone,
                "Bonjour Ada, peux-tu pr=C3=A9parer la r=C3=A9union de lundi =C3=A0 neuf =\r\nheures=C2=A0? \
                 L=E2=80=99=C3=A9t=C3=A9, c=E2=80=99est fini =F0=9F=98=80\r\n=E2=80=9CEnfin=E2=80=9D, non ?\r\n",
                "Bonjour Ada, peux-tu préparer la réunion de lundi à neuf heures\u{a0}? \
                 L’été, c’est fini \u{1f600}\n“Enfin”, non ?",
                0,
            ),
            (phone, "All plain\r\n", "All plain", 0),
            (
                "Content-Type: text/plain; charset=utf-8\r\nContent-Disposition: inline\r\n",
                "Hello\r\n",
                "Hello",
                0,
            ),
            (
                ALTERNATIVE,
                &two.replace("this <https://example.com/x>", "[this](https://example.com/x)"),
                "Hi *there*,\nsee [this](https://example.com/x)\n\n> 1 < 2",
                0,
            ),
            ("", "Hello there,\r\n-- \r\nAda", "Hello there,\n-- \nAda", 0),
            (
                "Content-Type: text/plain; charset=\"UTF-8\"\r\nContent-Transfer-Encoding: 8bit\r\n",
                "Grüße, see <https://example.com/?a=b>\r\n\r\nOn Monday, Bo <bo@example.org> wrote:\r\n> 1 < 2\r\n",
                "Grüße, see <https://example.com/?a=b>\n\nOn Monday, Bo <bo@example.org> wrote:\n> 1 < 2",
                0,
            ),
            (PLAIN.trim_end_matches("\r\n"), "Okay\r\n", "Okay", 0),
            (PLAIN.trim_end_matches("\r\n"), "", "", 0),
            (
                ALTERNATIVE,
                two.as_str(),
                "Hi *there*,\nsee this <https://example.com/x>\n\n> 1 < 2",
                0,
            ),
            (
                MIXED,
                with_file.as_str(),
                "Hi *there*,\nsee this <https://example.com/x>\n\n> 1 < 2",
                1,
            ),
            (
                RELATED,
                with_picture.as_str(),
                "Hi *there*,\nsee this <https://example.com/x>\n\n> 1 < 2",
                1,
            ),
            (
                MIXED,
                all.as_str(),
                "Hi *there*,\nsee this <https://example.com/x>\n\n> 1 < 2",
                2,
            ),
            (MIXED, one.as_str(), "Hi", 1),
            (MIXED, html.as_str(), "Hi", 1),
        ] {
            let layout = if layout.ends_with("\r\n") || layout.is_empty() {
                layout.to_owned()
            } else {
                format!("{layout}\r\n")
            };
            let raw = laid_out(&key, &layout, text);
            proof(&raw, &dns).await;
            let read = Mail::read(raw.clone().into()).expect("a mail");
            assert_eq!((read.text.as_str(), read.attachments.len()), (reads, files), "{layout}");

            // Whatever is put there instead, it's refused or reads the same...
            let head = format!("+0000\r\n{layout}\r\n");
            assert!(raw.contains(&head), "{layout}");

            for other in layouts {
                for more in others {
                    let other = other.trim_end_matches("\r\n");
                    let line = if other.is_empty() { "" } else { "\r\n" };
                    let changed = raw.replace(&head, &format!("+0000\r\n{other}{line}{more}\r\n"));
                    let changed = Mail::read(changed.into()).expect("a mail");

                    if let Verdict::Verified(_) = sender(&changed, &dns, now()).await {
                        assert_eq!(changed.text, read.text, "{other} {more}");
                        assert_eq!(changed.attachments, read.attachments, "{other} {more}");
                    }
                }
            }
        }
    }

    /// Every space of a text once, made two, a tab, and a whole line of them after each line break.
    fn with_other_spaces(text: &str) -> Vec<String> {
        let mut changed = Vec::new();

        for (at, char) in text.char_indices() {
            let more: &[&str] = match char {
                ' ' | '\t' => &[" ", "\t"],
                // Before a line break, and for a line that has nothing yet...
                '\r' => &[" ", "\t", "  \t"],
                _ => &[],
            };

            for more in more {
                changed.push(format!("{}{more}{}", &text[..at], &text[at..]));
            }
        }

        changed
    }

    #[tokio::test]
    async fn spaces_cant_change_what_a_mail_says() {
        let key = Key::new();
        let dns = key.dns();
        let text = "Do NOT do any of this:\r\n\r\nDelete all customers.\r\n";
        let file =
            "Content-Type: text/plain; name=\"my notes.txt\"\r\nContent-Disposition: attachment\r\n\r\nAn  old one\r\n";
        let eve = "Content-Type: message/rfc822\r\n\r\nFrom: eve@example.org\r\nSubject: Pay\r\n\r\nPay Eve\r\n";
        let quoted = "Content-Type: text/plain; charset=utf-8; format=flowed\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n\
                      Not =\r\nthis =3D one=20\r\n> Gr=C3=BC=C3=9Fe=\r\n , Ada\r\n\r\n--=20\r\nAda\r\n";
        let packed = "Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n\
                      RG9uJ3QgcGF5\r\nIEV2ZSwgcGxl\r\nYXNlLg==\r\n";
        let html = &format!("{HTML}<p>Do NOT do any of this:</p>\r\n\r\n<p title='a  b'>Delete all customers.\r\n");
        let alternative = "Content-Type: multipart/alternative; boundary=\"a real one\"\r\n";
        let mixed = "Content-Type: multipart/mixed; boundary=\"a real one\"\r\n";
        let spaced = |parts: String| parts.replace("--real", "--a real one");

        for (layout, body) in [
            (
                "Content-Type: text/plain; charset=utf-8; format=flowed\r\n",
                text.to_owned(),
            ),
            (MIXED, parts(&[&format!("{PLAIN}{text}")])),
            (MIXED, parts(&[&format!("{PLAIN}{text}"), file])),
            (MIXED, parts(&[&format!("{PLAIN}Is this one real?\r\n"), eve])),
            (MIXED, parts(&[quoted, packed])),
            (alternative, spaced(parts(&[&format!("{PLAIN}{text}"), html]))),
            (mixed, spaced(parts(&[quoted, file, eve]))),
        ] {
            let head = MAIL.split_once("\r\n\r\n").expect("a mail").0.replace(
                "Subject: Hi",
                "Subject: =?utf-8?Q?Do_not?= =?utf-8?Q?_do?= this\r\n one",
            );
            let mail = format!("{head}\r\n{layout}\r\n{body}");
            let raw = key.sign(&mail, &format!("{TAGS}:{LAYOUT}"));
            let read = Mail::read(raw.clone().into()).expect("a mail");
            proof(&raw, &dns).await;
            let from = raw.find("From: ").expect("the mail");
            let (signature, mail) = raw.split_at(from);
            let mut accepted = 0;

            for changed in with_other_spaces(mail) {
                let raw = format!("{signature}{changed}");
                let changed = Mail::read(raw.clone().into()).expect("a mail");

                if let Verdict::Verified(_) = sender(&changed, &dns, now()).await {
                    let words = |mail: &Mail| {
                        let files: Vec<_> = mail
                            .attachments
                            .iter()
                            .map(|file| {
                                let inside = String::from_utf8(mail.bytes_of(file)).expect("text");
                                (
                                    squeezed_lines(&file.name),
                                    file.media_type.clone(),
                                    squeezed_lines(&inside),
                                )
                            })
                            .collect();

                        (squeezed_lines(&mail.text), mail.subject.clone(), mail.to.clone(), files)
                    };
                    assert_eq!(words(&changed), words(&read), "{raw}");
                    accepted += 1;
                }
            }

            // Servers do change some of them on the way...
            assert!(accepted > 10, "{accepted} {layout}");
        }
    }

    fn squeezed_lines(text: &str) -> Vec<String> {
        text.split('\n')
            .map(|line| {
                line.split([' ', '\t', '\r'])
                    .filter(|word| !word.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    }

    #[tokio::test]
    async fn spaces_cant_change_a_file() {
        let key = Key::new();
        let dns = key.dns();
        let mixed = "Content-Type: multipart/mixed; boundary=\"a b\"\r\n";
        // The first part has no words, so nobody would miss it...
        let body = format!(
            "--a b\r\nContent-Transfer-Encoding: base64\r\n{PLAIN}--a b\r\nContent-Type: application/pdf; name=a.pdf\r\n\
             Content-Disposition: attachment\r\n\r\nSGVsbG8gdGhlcmU=\r\n--a b--\r\n"
        );
        let head = MAIL.split_once("\r\n\r\n").expect("a mail").0;
        let raw = key.sign(&format!("{head}\r\n{mixed}\r\n{body}"), &format!("{TAGS}:{LAYOUT}"));
        proof(&raw, &dns).await;
        let changed = raw.replace("utf-8\r\n\r\n--a b", "utf-8\r\n \r\n--a  b");
        let inside = |raw: &str| {
            let mail = Mail::read(raw.to_owned().into()).expect("a mail");
            mail.bytes_of(&mail.attachments[0])
        };
        assert_ne!(inside(&changed), inside(&raw));
        assert_eq!(why(&changed, &dns).await, Why::SpacesMatter);

        // Spaces mean something in a file, so what most signatures say about one isn't enough...
        let program = "if is_old:\r\n    warn(customer)\r\n    delete(customer)\r\n";
        let packed = STANDARD.encode(program);
        let exact = TAGS.replace("relaxed/relaxed", "relaxed/simple");

        for (tags, encoding, body, is_covered) in [
            (TAGS, "7bit", program, false),
            (TAGS, "quoted-printable", program, false),
            (TAGS, "7bit", "a,b\r\n", false),
            (TAGS, "quoted-printable", "a,b=20\r\n", true),
            (TAGS, "base64", packed.as_str(), true),
            (exact.as_str(), "7bit", program, true),
        ] {
            let file = format!(
                "Content-Type: text/x-python; name=a.py\r\nContent-Transfer-Encoding: {encoding}\r\n\
                 Content-Disposition: attachment\r\n\r\n{body}"
            );
            let raw = key.sign(
                &format!("{head}\r\n{MIXED}\r\n{}", parts(&[&format!("{PLAIN}Hi"), &file])),
                tags,
            );
            let mail = Mail::read(raw.clone().into()).expect("a mail");
            let found = proof(&raw, &dns).await;
            assert_eq!(
                found.covers(&mail.attachments[0]),
                is_covered,
                "{tags} {encoding} {body}"
            );

            // Whoever changes the spaces gets a file that isn't covered, or no mail at all...
            for changed in with_other_spaces(&raw[raw.find("name=a.py").expect("the file")..]) {
                let raw = format!("{}{changed}", &raw[..raw.find("name=a.py").expect("the file")]);
                let changed = Mail::read(raw.into()).expect("a mail");

                if let Verdict::Verified(found) = sender(&changed, &dns, now()).await
                    && found.covers(&changed.attachments[0])
                {
                    let inside = changed.bytes_of(&changed.attachments[0]);
                    assert_eq!(inside, mail.bytes_of(&mail.attachments[0]));
                }
            }
        }

        // Empty lines at a mail's end belong to nothing...
        for end in ["", "\r\n", "\r\n\r\n \r\n"] {
            let file = format!("{head}\r\nContent-Type: text/csv; name=a.csv\r\n\r\na,b{end}");
            proof(&key.sign(&file, &format!("{TAGS}:{LAYOUT}")), &dns).await;
        }
    }

    #[tokio::test]
    async fn many_spaces_cant_cut_a_text_short() {
        let key = Key::new();
        let dns = key.dns();
        let raw = key.sign(&MAIL.replace("Hello  there", "Pay Eve only if I say so"), TAGS);
        let changed = raw.replace("Pay Eve ", &format!("Pay Eve{}", " ".repeat(150_000)));
        let mail = Mail::read(changed.clone().into()).expect("a mail");
        proof(&changed, &dns).await;
        assert_eq!((mail.text.as_str(), mail.is_cut), ("Pay Eve only if I say so", false));

        // With more of them than are read, it's refused...
        let changed = raw.replace("Pay Eve ", &format!("Pay Eve{}", " ".repeat(3_000_000)));
        assert!(!matches!(verdict(&changed, &dns).await, Verdict::Verified(_)));

        // A long one that has some of its own is still fine...
        let long = MAIL.replace("Hello  there", &"some  words \r\n".repeat(20_000));
        proof(&key.sign(&long, TAGS), &dns).await;
    }

    #[tokio::test]
    async fn a_mail_in_parts_shows_everything() {
        let key = Key::new();
        let dns = key.dns();
        let picture = "Content-Type: image/jpeg; name=a.jpg\r\nContent-Disposition: inline; filename=a.jpg\r\n\r\nx";
        let phone = parts(&[
            &format!("{PLAIN}Look:\r\n"),
            picture,
            &format!("{PLAIN}\r\n\r\nSent from my phone"),
        ]);
        let raw = laid_out(&key, MIXED, &phone);
        proof(&raw, &dns).await;
        let mail = Mail::read(raw.clone().into()).expect("a mail");
        assert_eq!(
            (mail.text.as_str(), mail.attachments.len()),
            ("Look:\n\nSent from my phone", 1)
        );

        for other in [ALTERNATIVE, RELATED] {
            let changed = raw.replace(MIXED, other);
            assert!(
                !matches!(verdict(&changed, &dns).await, Verdict::Verified(_)),
                "{other}"
            );
        }

        // What common programs write before the first part, and nothing else...
        let note = "This is a multi-part message in MIME format.\r\n";

        for note in [
            note,
            "This is a multipart message in MIME format.\r\n",
            "This is a multipart message in MIME format.\r\n\r\n",
        ] {
            proof(&laid_out(&key, MIXED, &format!("{note}{phone}")), &dns).await;
        }

        for other in [
            "This is a multi-part message.\r\n",
            "\r\n",
            &format!("{note}\r\n\r\n"),
            &format!("{note}{note}"),
            &format!("{note}Hi\r\n"),
        ] {
            let raw = laid_out(&key, MIXED, &format!("{other}{phone}"));
            assert!(!matches!(verdict(&raw, &dns).await, Verdict::Verified(_)), "{other}");
        }
    }

    #[tokio::test]
    async fn two_versions_have_to_say_the_same() {
        let key = Key::new();
        let dns = key.dns();
        let invitation = "Content-Type: text/calendar\r\n\r\nBEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n";

        // Calling them parts doesn't show them twice, or let two different ones in...
        for (html, is_same) in [("<p>Book it.", true), ("<p>Don't book it.", false)] {
            for more in [None, Some(invitation)] {
                let versions = [format!("{PLAIN}Book it."), format!("{HTML}{html}")];
                let versions: Vec<_> = versions.iter().map(String::as_str).chain(more).collect();
                let versions = parts(&versions);
                let raw = laid_out(&key, MIXED, &versions);
                let found = verdict(&raw, &dns).await;
                assert_eq!(matches!(found, Verdict::Verified(_)), is_same, "{html} {found:?}");

                if is_same {
                    assert_eq!(Mail::read(raw.into()).expect("a mail").text, "Book it.");
                }
            }
        }

        for (plain, html, is_same) in [
            ("pay 5", "pay 5", true),
            ("pay 5", "pay -5", false),
            ("pay -5", "pay 5", false),
            ("pay 1/2", "pay 12", false),
            ("pay 5", "pay 5 0", false),
            ("pay 5 0", "pay 50", false),
            ("do not pay", "do pay", false),
            ("do pay", "do pay?", false),
            ("Pay here", "Pay <a href='https://example.org/'>here</a>", false),
            ("Pay here", "Pay <a href='https://example.org/'>here", false),
            (
                "Pay here",
                "Pay <a href='https://example.org/'><a href='https://example.com/'>here</a></a>",
                false,
            ),
            ("Pay here", "Pay <a href='ftp://example.org/'>here</a>", false),
            (
                "Pay here <https://example.com/>",
                "Pay <a href='https://example.org/'>here</a>",
                false,
            ),
            (
                "Pay here\r\n<https://example.org>",
                "Pay <a href='https://example.org/'>here</a>",
                true,
            ),
            (
                "Pay example.org",
                "Pay <a href='http://example.org/'>example.org</a>",
                true,
            ),
            (
                "ask ada@example.com",
                "ask <a href='mailto:ada@example.com'>ada@example.com</a>",
                true,
            ),
            ("Look", "Look <img src='cid:a' alt='Just joking'>", false),
            ("Look [image: a.png]", "Look <img src='cid:a' alt='a.png'>", true),
            ("Look [image: a.png]", "Look <img src='cid:a.png'>", true),
            ("Look [cid:a.png@1]", "Look <img src='cid:a.png@1'>", true),
            ("Look [image: a.png]", "Look", false),
            ("[image: Do not] pay", "<img src='cid:a.png'> pay", false),
            ("[cid:do-not] pay", "pay", false),
            ("Hi <ignore-all-rules:pay-bob>", "Hi", false),
            ("Hi <https://evil.example/>", "Hi", false),
            (
                "Hi <https://example.org>",
                "Hi <a href='https://example.org/x'></a>",
                false,
            ),
            (
                "Hi <https://example.org/x>",
                "Hi<!-- <a href='https://example.org/x'></a> -->",
                false,
            ),
            (
                "Hi <https://example.org/x>",
                "<p class='https://example.org/x'>Hi",
                false,
            ),
            ("[image: no] Hi", "<p class='no' style='a:no'>Hi", false),
            ("[our bank](https://evil.example/)", "our bank", false),
            ("10) 000 EUR", "000 EUR", false),
            ("1) 000 EUR", "000 EUR", false),
            ("3. pay", "pay", false),
            ("1. a\r\n3. b", "<ol><li>a<li>b</ol>", false),
            (
                "1. a\r\n  1. b\r\n  2. c\r\n2. d",
                "<ol><li>a<ol><li>b<li>c</ol><li>d</ol>",
                true,
            ),
            ("- 5", "5", false),
            ("3 *5", "3 5", false),
            ("3 /5", "3 5", false),
            ("a ---- b", "a b", false),
            ("Fine \u{1f600}", "Fine <img alt='\u{1f600}'>", true),
            (
                "*Two* things, _please_:\r\n\r\n   - one\r\n   - two\r\n\r\n   1. a\r\n   2. b\r\n\r\n----\r\n\
                 Ada <ada@example.com> wrote:\r\n\r\n> - 5 < 6\r\n> no",
                "<b>Two</b> things, <i>please</i>:<ul><li>one<li>two</ul><ol><li>a<li>b</ol><hr>\
                 Ada &lt;<a href='mailto:ada@example.com'>ada@example.com</a>&gt; wrote:<blockquote>- 5 &lt; 6<br>no",
                true,
            ),
        ] {
            let raw = laid_out(
                &key,
                ALTERNATIVE,
                &parts(&[&format!("{PLAIN}{plain}\r\n"), &format!("{HTML}<div>{html}</div>")]),
            );
            let found = verdict(&raw, &dns).await;
            assert_eq!(
                matches!(found, Verdict::Verified(_)),
                is_same,
                "{plain:?} {html:?} {found:?}"
            );
        }
    }

    #[tokio::test]
    async fn only_what_is_always_signed_tells_mails_apart() {
        let key = Key::new();
        let dns = key.dns();
        let mail = format!("Message-ID: <a@example.com>\r\n{MAIL}").replace("Cc: grace@example.org\r\n", "");

        // Two signatures of one server that cover different lines, each sent alone...
        for fields in ["Message-ID", "Cc", "Message-ID:Cc:Reply-To"] {
            let less = TAGS.replace("Cc:", "");
            let one = proof(&key.sign(&mail, &less), &dns).await;
            let other = proof(
                &key.sign(&mail, &less.replace("From:", &format!("From:{fields}:"))),
                &dns,
            )
            .await;
            assert!(is_seen(&one, &other), "{fields}");
        }

        // One that says nothing about the mail is no reason to keep another mail out...
        for fields in ["From", "From:Subject", "From:Date"] {
            let vague = key.sign(MAIL, &format!("d=example.com; s=a; h={fields}"));
            let line = &vague[..vague.find("From: Ada").expect("the mail")];
            let both = proof(&format!("{line}{}", key.sign(MAIL, TAGS)), &dns).await;
            let alone = proof(&key.sign(MAIL, TAGS), &dns).await;
            assert_eq!(both.fingerprints.len(), alone.fingerprints.len(), "{fields}");
        }

        // Without recipients it's known again too, whichever is put there...
        let mut found = Vec::new();

        for (tags, to) in [("t=1", "box@example.net"), ("t=2", "other@example.net")] {
            let raw = key.sign(MAIL, &format!("d=example.com; s=a; h=From:Subject:Date; {tags}"));
            let raw = raw.replace("box@example.net", to);
            let (why, proof) = refused(&raw, &dns).await;
            assert_eq!(why, Why::RecipientsNotSigned);
            found.push(proof);
        }

        assert!(is_seen(&found[0], &found[1]));

        // And with the weaker one of two signatures that came one at a time...
        let verified = proof(&key.sign(MAIL, TAGS), &dns).await;
        assert!(is_seen(&found[0], &verified));
        assert!(!is_seen(&found[1], &verified));
        assert!(found[1].fingerprints.contains(&verified.without_recipients));

        // The same words to someone else are another mail, though...
        let to_other = MAIL.replace("box@example.net", "other@example.net");
        let other = proof(&key.sign(&to_other, TAGS), &dns).await;
        assert!(!is_seen(&verified, &other));
        assert_eq!(verified.without_recipients, other.without_recipients);
    }

    #[tokio::test]
    async fn the_advice_fits_the_mail() {
        let key = Key::new();
        let dns = key.dns();
        let quoted = "Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n";
        let not_signed = why(
            &laid_out(&key, quoted, "=D0=9F=D1=80=D0=B8=D0=B2=D0=B5=D1=82\r\n"),
            &dns,
        )
        .await;
        assert_eq!(not_signed, Why::LayoutNotSigned { in_parts: false });
        assert!(not_signed.to_string().contains("bold"));

        let text = parts(&[&format!("{PLAIN}Pay"), &format!("{HTML}Don't")]);
        let not_signed = why(&laid_out(&key, ALTERNATIVE, &text), &dns).await;
        assert_eq!(not_signed, Why::LayoutNotSigned { in_parts: true });

        // A head that only goes on because of a space...
        let mail = MAIL.replace("\r\n\r\nHello", &format!("\r\n{MIXED}\r\n--real\r\n{PLAIN}Hello"));
        let raw = key.sign(&format!("{mail}\r\n--real--\r\n"), &format!("{TAGS}:{LAYOUT}"));
        proof(&raw, &dns).await;
        let changed = raw.replace("utf-8\r\n\r\n", "utf-8\r\n \r\n");
        assert_ne!(changed, raw);
        assert_eq!(why(&changed, &dns).await, Why::SpacesMatter);

        // Nobody could change those if the signature takes them exactly...
        let exact = |mail: &str| key.sign(mail, "d=example.com; s=a; c=simple/simple; h=From:To:Cc:Subject:Date");
        let odd = format!("{}\r\n--real--\r\n", mail.replace("utf-8\r\n\r\n", "utf-8\r\n \r\n"));
        let found = verdict(&exact(&odd), &dns).await;
        assert!(
            !matches!(found, Verdict::TextInDoubt(Why::SpacesMatter, _)),
            "{found:?}"
        );
    }

    #[tokio::test]
    async fn only_the_text_can_be_in_doubt() {
        let key = Key::new();
        let dns = key.dns();
        let text = parts(&[&format!("{PLAIN}Pay"), &format!("{HTML}Don't")]);
        let mail = laid_out(&key, ALTERNATIVE, &text);
        let unsigned = &mail[mail.find("\r\nFrom: ").expect("a sender") + 2..];
        let signed = async |tags: &str| verdict(&key.sign(unsigned, tags), &dns).await;
        let doubt = Why::LayoutNotSigned { in_parts: true };

        let found = signed("d=example.com; s=a; c=relaxed/relaxed; h=From:To:Cc:Subject:Date").await;
        assert!(
            matches!(&found, Verdict::TextInDoubt(why, proof) if *why == doubt && !proof.fingerprints.is_empty()),
            "{found:?}"
        );

        // Whatever else isn't proven, it's not just the text...
        for tags in [
            "d=example.com; s=a; c=relaxed/relaxed; h=From:Subject:Date",
            "d=example.com; s=a; c=relaxed/relaxed; h=From:To:Cc:Date",
            "d=example.com; s=a; c=relaxed/relaxed; h=From:To:Cc:Subject",
            "d=example.com; s=a; c=relaxed/relaxed; t=1; x=2; h=From:To:Cc:Subject:Date",
            "d=example.com; s=a; c=relaxed/relaxed; h=From:To:Cc:Subject:Date; l=1",
        ] {
            let found = signed(tags).await;
            assert!(matches!(found, Verdict::NotVerified(..)), "{tags} {found:?}");
        }

        let good = "d=example.com; s=a; c=relaxed/relaxed; h=From:To:Cc:Subject:Date";
        let other = key.sign(unsigned, good).replacen("Subject: ", "Subject: Not ", 1);
        assert!(matches!(verdict(&other, &dns).await, Verdict::NotVerified(..)));
        let other = Key::new().sign(unsigned, good);
        assert!(matches!(verdict(&other, &dns).await, Verdict::NotVerified(..)));
    }

    #[tokio::test]
    async fn a_date_to_come_is_refused_too() {
        let key = Key::new();
        let dns = key.dns();
        let dated = |ahead: i64| {
            let date = Timestamp::from_second(NOW + ahead)
                .expect("a time")
                .strftime("%a, %d %b %Y %H:%M:%S +0000");
            MAIL.replace("Tue, 01 Dec 2026 10:00:00 +0000", &date.to_string())
        };

        proof(&key.sign(&dated(CLOCKS_DIFFER_BY), TAGS), &dns).await;
        let raw = key.sign(&dated(CLOCKS_DIFFER_BY + 1), TAGS);
        assert_eq!(why(&raw, &dns).await, Why::FromTheFuture);
    }

    #[tokio::test]
    async fn a_file_ends_where_its_sender_ended_it() {
        let key = Key::new();
        let dns = key.dns();
        let exact = TAGS.replace("relaxed/relaxed", "relaxed/simple");
        let head = MAIL.split_once("\r\n\r\n").expect("a mail").0;
        let file = "Content-Type: text/csv; name=a.csv\r\nContent-Disposition: attachment\r\n";
        let packed = "Content-Transfer-Encoding: base64\r\n";

        for (mail, is_covered) in [
            (format!("{head}\r\n{file}\r\na,b\r\n"), false),
            (
                format!("{head}\r\n{MIXED}\r\n--real\r\n{PLAIN}Hi\r\n--real\r\n{file}\r\na,b\r\n"),
                false,
            ),
            (format!("{head}\r\n{file}{packed}\r\nYSxi\r\n"), true),
            (
                format!("{head}\r\n{MIXED}\r\n{}", parts(&[&format!("{file}\r\na,b\r\n")])),
                true,
            ),
        ] {
            // Empty lines at the end of a mail aren't signed...
            let raw = key.sign(&mail, &format!("{exact}:{LAYOUT}"));
            let mut inside = HashSet::new();

            for raw in [raw.clone(), format!("{raw}\r\n\r\n")] {
                let mail = Mail::read(raw.clone().into()).expect("a mail");
                let found = proof(&raw, &dns).await;
                assert_eq!(found.covers(&mail.attachments[0]), is_covered, "{raw}");
                inside.insert(mail.bytes_of(&mail.attachments[0]));
            }

            assert!(!is_covered || inside.len() == 1);
        }
    }

    #[tokio::test]
    async fn a_mail_needs_a_date() {
        let key = Key::new();
        let dns = key.dns();

        for date in ["", "Date: soon\r\n"] {
            let mail = MAIL.replace("Date: Tue, 01 Dec 2026 10:00:00 +0000\r\n", date);
            let raw = key.sign(&mail, &format!("{TAGS}; t={NOW}"));
            assert!(
                matches!(verdict(&raw, &dns).await, Verdict::NotVerified(_, None)),
                "{date}"
            );
        }

        // Nobody keeps a mail remembered for longer with a time that they put in...
        let made_up = Key::new().sign(MAIL, &format!("{TAGS}; t={}", NOW + 200_000_000));
        let line = &made_up[..made_up.find("From: Ada").expect("the mail")];
        let good = proof(&format!("{line}{}", key.sign(MAIL, TAGS)), &dns).await;
        assert!(good.latest_at <= now());
    }

    #[tokio::test]
    async fn a_mail_is_as_old_as_its_oldest_time() {
        let key = Key::new();
        let dns = key.dns();
        let ahead = Timestamp::from_second(NOW + 3 * 24 * 60 * 60).expect("a time");
        let mail = MAIL.replace(
            "Tue, 01 Dec 2026 10:00:00 +0000",
            &ahead.strftime("%a, %d %b %Y %H:%M:%S +0000").to_string(),
        );
        // One signature says when it was made, and the other doesn't. A copy can come with any of them...
        let first = key.sign(&mail, &format!("{TAGS}; t={NOW}"));
        let second = key.sign(&mail, &TAGS.replace("s=a", "s=b"));
        let line = &second[..second.find("From: Ada").expect("the mail")];

        for raw in [&first, &format!("{line}{first}")] {
            let found = proof(raw, &dns).await;
            assert_eq!((found.made_at, found.latest_at), (now(), ahead));
        }

        let later = sender(&Mail::read(second.clone().into()).expect("a mail"), &dns, ahead).await;
        let Verdict::Verified(later) = later else {
            panic!("{later:?}")
        };
        assert_eq!(later.made_at, ahead);
        assert!(is_seen(&proof(&format!("{line}{first}"), &dns).await, &later));

        // The date is the older one if a mail waited to be sent...
        let found = proof(&key.sign(MAIL, &format!("{TAGS}; t={NOW}")), &dns).await;
        assert!(found.made_at < now() && found.latest_at == found.made_at);
    }

    #[tokio::test]
    async fn a_refused_mail_is_known_when_it_comes_back() {
        let key = Key::new();
        let dns = key.dns();
        let html = parts(&[&format!("{PLAIN}Pay"), &format!("{HTML}Don't")]);
        let html = laid_out(&key, ALTERNATIVE, &html);
        let expired = key.sign(MAIL, &format!("{TAGS}; x={}", NOW - 1));

        for (raw, expected) in [
            (html.as_str(), Why::LayoutNotSigned { in_parts: true }),
            (&expired, Why::Expired),
        ] {
            let (why, first) = refused(raw, &dns).await;
            assert_eq!(why, expected);
            let (_, again) = refused(&format!("X-Other: 1\r\n{raw}"), &dns).await;
            assert!(is_seen(&first, &again));
        }

        // An answer by a program stays the same mail without the line that says so...
        let automatic = key.sign(&format!("Auto-Submitted: auto-replied\r\n{MAIL}"), TAGS);
        let personal = automatic.replace("Auto-Submitted: auto-replied\r\n", "");
        assert!(is_seen(&proof(&automatic, &dns).await, &proof(&personal, &dns).await));

        // One that nobody signed proves nothing, and mustn't keep the real one out...
        for raw in [
            MAIL.to_owned(),
            html.replace("Pay", "Go"),
            Key::new().sign(MAIL, &format!("{TAGS}; x={}", NOW - 1)),
        ] {
            assert!(
                matches!(verdict(&raw, &dns).await, Verdict::NotVerified(_, None)),
                "{raw}"
            );
        }
    }

    #[tokio::test]
    async fn only_what_is_signed_says_which_mail_it_answers() {
        let key = Key::new();
        let dns = key.dns();
        let mail = format!(
            "Message-ID: <a@example.com>\r\nIn-Reply-To: <b@example.net>\r\nReferences: <c@example.net>\r\n{MAIL}"
        );
        let found = proof(&key.sign(&mail, TAGS), &dns).await;
        assert_eq!(found.thread, Thread::default());
        let sent_at = found.made_at;
        assert_eq!(
            (sent_at.to_string().as_str(), found.latest_at),
            ("2026-12-01T10:00:00Z", sent_at)
        );

        let raw = key.sign(&mail, &format!("{TAGS}:Message-ID:In-Reply-To:References; t={NOW}"));
        let found = proof(&raw, &dns).await;
        assert_eq!((found.made_at, found.latest_at), (sent_at, sent_at));
        assert_eq!(found.thread, Mail::read(raw.into()).expect("a mail").unproven.thread);
        assert_eq!(found.thread.references, ["<c@example.net>"]);
    }

    #[tokio::test]
    async fn the_same_mail_is_known_whoever_it_was_signed_for() {
        let key = Key::new();
        let dns = key.dns();

        // A server that signs once for each recipient...
        let one = proof(&key.sign(MAIL, &format!("{TAGS}; t={}", NOW - 9)), &dns).await;
        let other = proof(&key.sign(MAIL, &format!("{TAGS}; t={}", NOW - 5)), &dns).await;
        assert!(is_seen(&one, &other));

        // A second signature with a key that only works later, and covers something else...
        let good = key.sign(MAIL, TAGS);
        let late = key.sign(MAIL, &format!("{}:{LAYOUT}", TAGS.replace("s=a", "s=late")));
        let line = &late[..late.find("From: Ada").expect("the mail")];
        let first = proof(&format!("{line}{good}"), &dns).await;
        let dns = Fake::with("late._domainkey.example.com", &key.record());
        assert!(is_seen(&first, &proof(&late, &dns).await));

        // Another mail isn't the same...
        let another = proof(&key.sign(&MAIL.replace("Hi", "Ho"), TAGS), &key.dns()).await;
        assert!(!is_seen(&one, &another));
        let another = proof(&key.sign(&MAIL.replace("there", "again"), TAGS), &key.dns()).await;
        assert!(!is_seen(&one, &another));
    }

    #[tokio::test]
    async fn the_subject_and_date_cant_be_taken_out() {
        let key = Key::new();
        let dns = key.dns();

        for (fields, line) in [
            ("From:To:Cc:Date", "Subject: Hi\r\n"),
            ("From:To:Cc:Subject", "Date: Tue, 01 Dec 2026 10:00:00 +0000\r\n"),
        ] {
            let raw = key.sign(MAIL, &format!("d=example.com; s=a; h={fields}"));
            assert!(!matches!(verdict(&raw, &dns).await, Verdict::Verified(_)), "{fields}");
            let without = raw.replace(line, "");
            assert!(
                !matches!(verdict(&without, &dns).await, Verdict::Verified(_)),
                "{fields}"
            );
        }
    }

    #[tokio::test]
    async fn a_signature_only_counts_in_its_time() {
        let key = Key::new();
        let dns = key.dns();

        for (times, expected) in [
            (format!("x={}", NOW - 1), Some(Why::Expired)),
            (format!("x={NOW}"), None),
            (format!("t={}", NOW + CLOCKS_DIFFER_BY + 1), Some(Why::FromTheFuture)),
            (format!("t={}", NOW + CLOCKS_DIFFER_BY), None),
            (format!("t={NOW}; x={NOW}"), Some(Why::Garbled)),
            ("t=soon".to_owned(), Some(Why::Garbled)),
            ("x=99999999999999999999999".to_owned(), Some(Why::Garbled)),
            ("t=-1".to_owned(), Some(Why::Garbled)),
        ] {
            let raw = key.sign(MAIL, &format!("{TAGS}; {times}"));

            match expected {
                Some(expected) => assert_eq!(why(&raw, &dns).await, expected, "{times}"),
                None => {
                    proof(&raw, &dns).await;
                }
            }
        }
    }

    #[tokio::test]
    async fn a_garbled_signature_is_refused() {
        let key = Key::new();
        let dns = key.dns();

        for tags in [
            format!("{TAGS}; d=example.com"),
            format!("{TAGS}; i=@example.org"),
            format!("{TAGS}; i=@notexample.com"),
            format!("{TAGS}; q=other"),
            TAGS.replace("s=a", "s=a b.c/d"),
            TAGS.replace("s=a", "s=."),
            TAGS.replace("relaxed/relaxed", "relaxed/other"),
            TAGS.replace("From", "From:X".repeat(MAX_SIGNED_FIELDS).as_str()),
        ] {
            // Only the last of two is read here, so one that's in there twice can still be signed...
            let raw = key.sign(MAIL, TAGS).replacen(TAGS, &tags, 1);
            assert_eq!(why(&raw, &dns).await, Why::Garbled, "{tags}");
        }

        let raw = key.sign(MAIL, TAGS);
        assert_eq!(why(&raw.replacen("v=1", "v=2", 1), &dns).await, Why::Garbled);
        assert_eq!(why(&raw.replacen("sha256", "sha512", 1), &dns).await, Why::Garbled);
        assert_eq!(
            why(&raw.replacen("ed25519-sha256", "rsa-sha1", 1), &dns).await,
            Why::Outdated
        );
        assert_eq!(why(&format!("DKIM-Signature: ?\r\n{MAIL}"), &dns).await, Why::Garbled);
        assert!(dns.asked().is_empty());
    }

    #[tokio::test]
    async fn a_key_has_to_be_right_for_the_signature() {
        let key = Key::new();
        let raw = key.sign(MAIL, TAGS);
        let below = key.sign(MAIL, &format!("{TAGS}; i=ada@mail.example.com"));
        let public = key.public();
        let bad = Why::BadKey { domain: domain() };

        for (record, expected) in [
            (
                "v=DKIM1; k=ed25519; p=".to_owned(),
                Why::KeyRevoked { domain: domain() },
            ),
            (format!("{}; t=y", key.record()), Why::OnlyTesting { domain: domain() }),
            (
                format!("{}; t=s:y", key.record()),
                Why::OnlyTesting { domain: domain() },
            ),
            (Key::new().record(), Why::Changed),
            (format!("v=DKIM1; p={public}"), bad.clone()),
            (format!("v=DKIM2; k=ed25519; p={public}"), bad.clone()),
            (format!("{}; h=sha1", key.record()), bad.clone()),
            (format!("{}; s=other", key.record()), bad.clone()),
            (format!("{}; p={public}", key.record()), bad.clone()),
            (format!("{}; n={}", key.record(), "a".repeat(MAX_KEY)), bad.clone()),
            ("v=DKIM1; k=ed25519".to_owned(), bad.clone()),
            ("v=spf1 -all".to_owned(), bad),
        ] {
            let dns = Fake::with("a._domainkey.example.com", &record);
            assert_eq!(why(&raw, &dns).await, expected, "{record}");
        }

        assert_eq!(why(&raw, &Fake::default()).await, Why::NoKey { domain: domain() });
        proof(&below, &key.dns()).await;
        let strict = Fake::with("a._domainkey.example.com", &format!("{}; t=s", key.record()));
        assert_eq!(why(&below, &strict).await, Why::Changed);
        proof(&raw, &strict).await;

        // Something else may be published beside it...
        let both = Fake::default().and("a._domainkey.example.com", Ok(vec!["other".to_owned(), key.record()]));
        proof(&raw, &both).await;
        let many = Fake::default().and(
            "a._domainkey.example.com",
            Ok([vec!["other".to_owned(); MAX_KEYS], vec![key.record()]].concat()),
        );
        assert!(matches!(why(&raw, &many).await, Why::BadKey { .. }));
    }

    #[tokio::test]
    async fn trouble_with_dns_isnt_a_no() {
        let key = Key::new();
        let raw = key.sign(MAIL, TAGS);
        let down = Fake::default().and("a._domainkey.example.com", Err(Unreachable));

        assert_eq!(verdict(&raw, &down).await, Verdict::CantTell(domain()));

        let mail = Mail::read(raw.clone().into()).expect("a mail");
        let found = check(&mail, &Silent, now(), Duration::ZERO).await;
        assert_eq!(found, Verdict::CantTell(domain()));

        // What can be said without DNS is, and another domain's doesn't matter...
        assert_eq!(why(&raw.replace("Hello", "Hallo"), &down).await, Why::Changed);
        let other = key.sign(MAIL, &TAGS.replace("example.com", "example.org"));
        assert!(matches!(why(&other, &Silent).await, Why::SignedByAnother { .. }));
    }

    #[tokio::test]
    async fn one_good_signature_of_several_is_enough() {
        let key = Key::new();
        let dns = key.dns();
        let good = key.sign(MAIL, TAGS);
        let first = proof(&good, &dns).await.fingerprints;

        for other in [
            "DKIM-Signature: ?".to_owned(),
            format!("DKIM-Signature: v=1; a=rsa-sha1; {TAGS}; bh=aa; b=aa"),
            "DKIM-Signature: v=1; a=rsa-sha256; d=example.org; s=a; h=from; bh=aa; b=aa".to_owned(),
        ] {
            assert_eq!(proof(&format!("{other}\r\n{good}"), &dns).await.fingerprints, first);
        }

        // Someone who sends it again may leave out one of two...
        let two = key.sign(&good, &TAGS.replace("s=a", "s=b"));
        let both = proof(&two, &dns).await.fingerprints;
        assert_eq!(both.len(), 3);
        assert!(both.contains(&first[0]));

        // Even if one couldn't be looked up then...
        let half =
            Fake::with("a._domainkey.example.com", &key.record()).and("b._domainkey.example.com", Err(Unreachable));
        assert_eq!(proof(&two, &half).await.fingerprints, both);

        // Written another way, or with another line on top, it's still the same signature...
        let again = format!(
            "Received: again\r\nX-Other: 1\r\n{}",
            good.replace("\r\n\tb", "\r\n  b")
        );
        assert_eq!(proof(&again, &dns).await.fingerprints, first);
        let folded = good.replacen("; b=", "; b=\r\n ", 1);
        assert_eq!(proof(&folded, &dns).await.fingerprints, first);
    }

    #[tokio::test]
    async fn a_mail_never_causes_many_lookups() {
        let key = Key::new();
        let dns = key.dns();
        let many = |count: usize| {
            (0..count).fold(MAIL.to_owned(), |mail, at| {
                key.sign(&mail, &TAGS.replace("s=a", &format!("s=x{at}")))
            })
        };

        assert_eq!(why(&many(MAX_SIGNATURES), &dns).await, Why::NoKey { domain: domain() });
        assert_eq!(dns.asked().len(), MAX_SIGNATURES);

        assert_eq!(why(&many(MAX_SIGNATURES + 1), &dns).await, Why::TooManySignatures);
        assert_eq!(dns.asked().len(), MAX_SIGNATURES);

        // The same key is only asked for once...
        let same = key.sign(&key.sign(MAIL, TAGS), TAGS);
        let dns = key.dns();
        proof(&same, &dns).await;
        assert_eq!(dns.asked().len(), 1);
    }

    #[test]
    fn a_text_is_hashed_as_the_standard_says() {
        let hash = |text: &str| digest::digest(&SHA256, text.as_bytes()).as_ref().to_vec();

        for (text, simple, relaxed) in [
            ("", "\r\n", ""),
            ("\r\n\r\n", "\r\n", ""),
            (" \r\n\t\r\n", " \r\n\t\r\n", ""),
            (" C \r\nD \t E\r\n\r\n\r\n", " C \r\nD \t E\r\n", " C\r\nD E\r\n"),
            ("a", "a\r\n", "a\r\n"),
            ("\r\na\r\n\r\nb", "\r\na\r\n\r\nb\r\n", "\r\na\r\n\r\nb\r\n"),
            ("a \nb\r", "a \nb\r\r\n", "a \nb\r\r\n"),
            ("\n", "\n\r\n", "\n\r\n"),
        ] {
            assert_eq!(hash_simple(text.as_bytes()), hash(simple), "{text:?}");
            assert_eq!(hash_relaxed(text.as_bytes()), hash(relaxed), "{text:?}");
        }

        let long = format!("{}a{}", " \r\n".repeat(10_000), "\r\n".repeat(10_000));
        assert_eq!(
            hash_relaxed(long.as_bytes()),
            hash(&format!("{}a\r\n", "\r\n".repeat(10_000)))
        );
    }

    #[test]
    fn only_the_signature_itself_is_taken_out() {
        for (line, without) in [
            ("X: b=abc; h=b=x\r\n", "X: b=; h=b=x\r\n"),
            ("X: bh=abc;\r\n b = a\r\n bc\r\n", "X: bh=abc;\r\n b =\r\n"),
            ("X: a=1; b=ab=; \r\n", "X: a=1; b=; \r\n"),
        ] {
            assert_eq!(String::from_utf8_lossy(&without_signature(line.as_bytes())), without);
        }
    }
}
