//! Writing to a nano by mail. `mailbox` is set up once for the whole install, `accounts` links a person's
//! address, `inbox` reads what comes from there, `waiting` keeps what isn't certain, `replies` answers it and `outbox` sends that.

pub mod accounts;
pub mod inbox;
pub mod mailbox;
pub mod outbox;
pub mod replies;
pub mod waiting;
