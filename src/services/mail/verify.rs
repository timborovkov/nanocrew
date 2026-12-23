//! Checks who sent a mail by its DKIM signature (RFC 6376, 8301 and 8463), and by nothing else.
//!
//! It's stricter than a mail server is, which only sorts out spam: here the answer decides whose words
//! these are. So it only counts a signature from exactly the sender's own domain that covers all a
//! person would go by. What other servers wrote into the mail, such as `Authentication-Results`, is
//! never looked at, because anyone can write that.
//!
//! What it can't tell: whether the domain checks which of its own people writes, whether someone else
//! is in that mailbox, and whether the same mail came before. `Proof::fingerprints` is for the last.
//! Large providers also leave `Content-Type` unsigned. So someone who got hold of a signed mail could
//! still change which of its parts are shown, though not a word in them.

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

use super::Dns;
use super::message::{Head, Mail, normalize_domain};

/// How long all of a mail's lookups may take together.
const LOOK_UP_FOR: Duration = Duration::from_secs(10);

/// How many signatures of the sender's domain are checked. Each can take a lookup, and real mails
/// have one or two.
const MAX_SIGNATURES: usize = 5;
const MAX_TAGS: usize = 40;
const MAX_SIGNED_FIELDS: usize = 200;

/// How many records under one name are tried as a key, and how long one may be.
const MAX_KEYS: usize = 3;
const MAX_KEY: usize = 4 * 1024;

/// RFC 8301 allows no smaller RSA key. Many domains still have one of exactly this size.
const MIN_RSA_BITS: usize = 1024;

/// How far the sender's clock may be ahead, in seconds.
const CLOCKS_DIFFER_BY: i64 = 60 * 60;

/// What a mail may only have once (RFC 5322 and 2045). A second one could be shown instead of the one
/// that was signed.
const ONCE: [&str; 13] = [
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
    "MIME-Version",
];

/// Whether a mail's sender is who it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The domain of `Mail::from` vouches for its sender, recipients, subject and text.
    Verified(Proof),
    NotVerified(Why),
    /// The key of this domain couldn't be looked up. Try again later, and don't count it as a no.
    CantTell(String),
}

/// What a valid signature says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proof {
    /// One for each signature of the mail that its sender's domain made. Anyone who has a signed mail
    /// can send it again, maybe with some of its signatures left out. So save them all, and if any of a
    /// new mail's was seen before, it's the same mail.
    pub fingerprints: Vec<String>,
    /// When it was signed, if the signature says so. Unlike `Mail::sent_at`, this is always signed.
    pub signed_at: Option<Timestamp>,
}

/// Why nobody can say that a mail is from its sender. As text, it's for whoever sent it or runs the
/// mailbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// The lines at its start aren't written as they must be.
    Damaged,
    /// It doesn't name exactly one sender.
    NoOneSender,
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
    /// The sender, subject and text are proven, and only who it was for isn't. Someone who has the mail
    /// could have sent it on to a nano, so never take it as said to one.
    RecipientsNotSigned(Proof),
    Expired,
    /// It was signed later than now.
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
            Self::RecipientsNotSigned(_) => f.write_str(
                "This mail is from its sender, but its signature leaves out who it was for. So someone else could \
                 have sent it on. The sender's mail provider has to sign To and Cc too.",
            ),
            Self::Expired => {
                f.write_str("This mail's signature had already expired when the mail came in. Send it again.")
            }
            Self::FromTheFuture => f.write_str(
                "This mail was signed at a time that's still to come. The clock of the sender's mail server, or of \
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
            Self::NotVerified(why) => why.fmt(f),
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
        Err(why) => return Verdict::NotVerified(why),
    };
    let domain = signed.domain;
    let mut body = Body::new(mail.raw().get(mail.head.body..).unwrap_or_default());
    let mut keys: Vec<(String, Option<Vec<String>>)> = Vec::new();
    let mut proof: Option<Proof> = None;
    let mut only_sender: Option<Proof> = None;
    let mut fingerprints = Vec::new();
    let mut is_unsure = false;
    let mut problem = None;

    // One good signature is enough, but all are checked for their fingerprints...
    for signature in signed.signatures {
        let signature = match signature.and_then(|signature| signature.fits(mail, &mut body, received)) {
            Ok(signature) => signature,
            Err(why) => {
                problem.get_or_insert(why);
                continue;
            }
        };
        let name = format!("{}._domainkey.{domain}", signature.selector);
        let at = match keys.iter().position(|(known, _)| *known == name) {
            Some(at) => at,
            None => {
                let answer = timeout_at(until, dns.txt(&name)).await;
                keys.push((name, answer.ok().and_then(Result::ok)));
                keys.len() - 1
            }
        };
        let fingerprint = URL_SAFE_NO_PAD.encode(digest::digest(&SHA256, &signature.bytes));

        let Some(records) = &keys[at].1 else {
            is_unsure = true;
            // If it's good after all, the mail can come back with only this one...
            fingerprints.push(fingerprint);
            continue;
        };

        match signature.verify(records, &mail.head, mail.raw(), domain) {
            Ok(()) => {
                let found = Proof {
                    fingerprints: Vec::new(),
                    signed_at: signature.signed_at,
                };

                fingerprints.push(fingerprint);

                if signature.covers_recipients(mail) {
                    proof.get_or_insert(found);
                } else {
                    only_sender.get_or_insert(found);
                }
            }
            Err(why) => {
                problem.get_or_insert(why);
            }
        }
    }

    let with_all = |proof: Proof| Proof { fingerprints, ..proof };

    if let Some(proof) = proof {
        Verdict::Verified(with_all(proof))
    } else if is_unsure {
        Verdict::CantTell(domain.to_owned())
    } else if let Some(proof) = only_sender {
        Verdict::NotVerified(Why::RecipientsNotSigned(with_all(proof)))
    } else {
        Verdict::NotVerified(problem.unwrap_or(Why::Garbled))
    }
}

struct ToCheck<'m> {
    /// Where the sender's address is.
    domain: &'m str,
    /// Those that say they're from that domain.
    signatures: Vec<Result<Signature<'m>, Why>>,
}

/// Everything that can be said without a signature.
fn to_check(mail: &Mail) -> Result<ToCheck<'_>, Why> {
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
        return Ok(ToCheck { domain, signatures });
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
            if part.trim().is_empty() && parts.peek().is_none() {
                break;
            }

            let (name, value) = part.split_once('=')?;
            let name = name.trim();

            if name.is_empty() || tags.len() == MAX_TAGS || tags.iter().any(|(known, _)| *known == name) {
                return None;
            }

            tags.push((name, value.trim()));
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
            list.split(':')
                .any(|item| wanted.iter().any(|wanted| item.trim().eq_ignore_ascii_case(wanted)))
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
    fn fits(self, mail: &Mail, body: &mut Body, received: Timestamp) -> Result<Self, Why> {
        if self
            .signed_at
            .is_some_and(|signed| signed.as_second() > received.as_second().saturating_add(CLOCKS_DIFFER_BY))
        {
            return Err(Why::FromTheFuture);
        }

        if self.expires_at.is_some_and(|expires| received > expires) {
            return Err(Why::Expired);
        }

        if !self.covers(mail, "Subject") {
            return Err(Why::SubjectNotSigned);
        }

        if body.hash(self.body_form) != self.body_hash {
            return Err(Why::Changed);
        }

        Ok(self)
    }

    /// Whether it covers this field, if the mail has it. That's only certain because `ONCE` lets no
    /// second one by. If the mail had none when it was signed, one that was added isn't covered.
    fn covers(&self, mail: &Mail, name: &str) -> bool {
        mail.head.count(mail.raw(), name) == 0 || self.lists(name)
    }

    /// `To` has to be in its list even if the mail has none. Otherwise someone who has the mail could
    /// take that line out, and nothing would show that it was for someone else.
    fn covers_recipients(&self, mail: &Mail) -> bool {
        self.lists("To") && self.covers(mail, "Cc")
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
    if form == Form::Simple {
        text.extend_from_slice(line);
        return;
    }

    let colon = line.iter().position(|byte| *byte == b':').unwrap_or(line.len());
    let (name, value) = line.split_at(colon);
    let mut words = value
        .get(1..)
        .unwrap_or_default()
        .split(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
        .filter(|word| !word.is_empty());

    text.extend(name.iter().map(u8::to_ascii_lowercase));
    text.push(b':');
    text.extend_from_slice(words.next().unwrap_or_default());

    for word in words {
        text.push(b' ');
        text.extend_from_slice(word);
    }

    text.extend_from_slice(b"\r\n");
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

/// Spaces also count as one, or as none at the end of a line, and a mail without text as nothing.
fn hash_relaxed(text: &[u8]) -> Vec<u8> {
    let mut hash = digest::Context::new(&SHA256);
    let mut ready = Vec::with_capacity(8 * 1024);
    let mut breaks = 0_usize;
    let mut is_space = false;
    let mut is_empty = true;
    let mut at = 0;

    while let Some(&byte) = text.get(at) {
        if text[at..].starts_with(b"\r\n") {
            breaks += 1;
            is_space = false;
            at += 2;
            continue;
        }

        at += 1;

        if matches!(byte, b' ' | b'\t') {
            is_space = true;
            continue;
        }

        // Only now is it certain that these aren't at the end...
        for _ in 0..std::mem::take(&mut breaks) {
            ready.extend_from_slice(b"\r\n");
            flush(&mut hash, &mut ready, false);
        }

        if std::mem::take(&mut is_space) {
            ready.push(b' ');
        }

        ready.push(byte);
        is_empty = false;
        flush(&mut hash, &mut ready, false);
    }

    flush(&mut hash, &mut ready, true);

    if !is_empty {
        hash.update(b"\r\n");
    }

    hash.finish().as_ref().to_vec()
}

fn flush(hash: &mut digest::Context, ready: &mut Vec<u8>, now: bool) {
    if now || ready.len() >= 8 * 1024 {
        hash.update(ready);
        ready.clear();
    }
}

#[cfg(test)]
mod tests {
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
                        Subject: Hi\r\n\r\nHello  there \r\n\r\n";
    const TAGS: &str = "d=example.com; s=a; c=relaxed/relaxed; h=From:To:Cc:Subject";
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
            Verdict::NotVerified(why) => why,
            other => panic!("{other:?} for {raw}"),
        }
    }

    async fn proof(raw: &str, dns: &impl Dns) -> Proof {
        match verdict(raw, dns).await {
            Verdict::Verified(proof) => proof,
            other => panic!("{other:?} for {raw}"),
        }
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
                "too short" => found == Verdict::NotVerified(Why::KeyTooShort { domain: domain() }),
                "outdated" => found == Verdict::NotVerified(Why::Outdated),
                "partly" => found == Verdict::NotVerified(Why::PartlySigned),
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

        assert_eq!(found.signed_at, Timestamp::from_second(NOW - 60).ok());
        assert_eq!(found.fingerprints.len(), 1);
        assert_eq!(dns.asked(), ["a._domainkey.example.com"]);
        assert!(proof(&key.sign(MAIL, TAGS), &dns).await.signed_at.is_none());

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
        for tags in [TAGS.to_owned(), format!("{TAGS}:From:To:Cc:Subject")] {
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
        let raw = key.sign(&without, "d=example.com; s=a; h=From:To");
        proof(&raw, &dns).await;
        assert_eq!(
            why(&format!("Subject: Pay\r\n{raw}"), &dns).await,
            Why::SubjectNotSigned
        );
        assert!(matches!(
            why(&format!("Cc: eve@example.org\r\n{raw}"), &dns).await,
            Why::RecipientsNotSigned(_)
        ));
        let raw = key.sign(&without, "d=example.com; s=a; h=From:To:Cc:Subject");
        proof(&raw, &dns).await;
        assert_eq!(why(&format!("Subject: Pay\r\n{raw}"), &dns).await, Why::Changed);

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
        let with = |fields: &str| key.sign(MAIL, &format!("d=example.com; s=a; h={fields}"));

        assert_eq!(why(&with("From:To:Cc"), &dns).await, Why::SubjectNotSigned);
        assert_eq!(why(&with("To:Cc:Subject"), &dns).await, Why::Garbled);

        // The sender is proven here, so the same mail is still known again...
        let Why::RecipientsNotSigned(first) = why(&with("From:Subject"), &dns).await else {
            panic!("another reason")
        };
        assert_eq!(first.fingerprints.len(), 1);
        assert!(matches!(
            why(&with("From:To:Subject"), &dns).await,
            Why::RecipientsNotSigned(_)
        ));

        // Nor does it help to take out the lines that weren't signed...
        for (fields, unsigned) in [
            ("From:Subject", "To: box@example.net\r\nCc: grace@example.org\r\n"),
            ("From:Cc:Subject", "To: box@example.net\r\n"),
        ] {
            let raw = with(fields).replace(unsigned, "");
            assert!(matches!(why(&raw, &dns).await, Why::RecipientsNotSigned(_)), "{fields}");
        }

        // A length is refused even if it's that of the whole text...
        let whole = MAIL.split_once("\r\n\r\n").expect("a text").1.len();

        for length in [0, 5, whole] {
            let raw = key.sign(MAIL, &format!("d=example.com; s=a; h=From:To:Cc:Subject; l={length}"));
            assert_eq!(why(&raw, &dns).await, Why::PartlySigned, "{length}");
        }

        assert!(dns.asked().iter().all(|name| name == "a._domainkey.example.com"));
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
        assert_eq!(both.len(), 2);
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
