//! Writing to nanos from Slack, WhatsApp and other apps like them.
//!
//! Someone links their account there with a code, and from then on what they write to the bot goes to the
//! nano they picked. Yes and no to what a nano asks is only said here or in Telegram.

pub mod accounts;
pub mod inbox;
pub mod line;
pub mod outbox;
pub mod questions;
pub mod replies;
pub mod setup;
pub mod texts;
