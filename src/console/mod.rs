mod backup;
mod inspire;
mod passwords;
mod restore;
mod sso;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("inspire").hourly();
}
