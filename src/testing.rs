use std::time::Duration;

use laravel::Application;
use laravel::foundation::ApplicationBuilder;
use laravel::model::{create, update};

use crate::actions::devices::Login;
use crate::actions::{subagents, uploads};
use crate::models::{
    AuditEntry, Did, Nano, Person, Role, Run, RunStatus, SpaceMember, Subagent, SubagentKind, Trigger, User,
};
use crate::services::runner::Runner;

/// Whether the activity log has an entry of this kind, whoever it's about.
pub async fn is_logged(did: Did) -> laravel::Result<bool> {
    AuditEntry::query().filter(AuditEntry::did.eq(did)).exists().await
}

/// How often to look whether a nano is done. A minute in all, which is far longer than it takes, because the machine
/// may be busy.
const LOOKS: u32 = 6_000;
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(10);

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    configure_without_database().refresh_database()
}

/// For a test that brings a database of its own.
pub fn configure_without_database() -> ApplicationBuilder {
    crate::configure().for_testing(env!("CARGO_MANIFEST_DIR")).with_envs([
        ("AI_PROVIDER", "anthropic"),
        ("ANTHROPIC_API_KEY", "not-a-key"),
        ("APP_ENV", "testing"),
        ("APP_DEBUG", "true"),
        ("ALLOW_REGISTRATION", "false"),
        ("SIGN_UP_CODE", ""),
        // Most tests are about someone who works alone, whoever signed up first...
        ("SHARE_SERVER_MODEL", "true"),
        ("BCRYPT_ROUNDS", "4"),
        ("BROADCAST_CONNECTION", "discard"),
        ("BUILT_IN_SEARCH", ""),
        ("CACHE_STORE", "memory"),
        ("DB_CONNECTION", "sqlite"),
        ("DATABASE_URL", "sqlite::memory:"),
        ("FEATURE_STORE", "memory"),
        ("INERTIA_SSR", "false"),
        ("MAIL_MAILER", "log"),
        ("MODEL_LIST_URL", "off"),
        ("DO_NOT_TRACK", ""),
        ("MODEL_RETRY_PAUSE", "0"),
        // Most tests are about what a tool does, and not how a nano gets to it...
        ("TOOLS_ON_DEMAND", "false"),
        ("OTEL_EXPORTER_OTLP_ENDPOINT", ""),
        ("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", ""),
        ("OTEL_SDK_DISABLED", "true"),
        ("QUEUE_CONNECTION", "sync"),
        ("RAILWAY_SANDBOX_TOKEN", ""),
        // A test that forgets its fake sandbox would download the real one, which is over 1 GB...
        ("SANDBOX_IMAGE", "registry.test/computer"),
        ("SEARCH_ENGINE", "database"),
        ("SENTRY_DSN", ""),
        ("SESSION_DRIVER", "memory"),
        ("SMS_SENDER", "log"),
        // Nobody has this address, so no test can reach the real one...
        ("TELEGRAM_API_URL", "https://telegram.test"),
        ("TELEMETRY", "off"),
        ("WORKFLOW_STORE", "memory"),
    ])
}

/// Who hired a nano, for a test about someone who works alone.
pub async fn owner(nano: &Nano) -> laravel::Result<Person> {
    Ok(Person::from(&User::find_or_fail(nano.creator_id).await?))
}

/// The space a person made with a factory starts out in.
pub fn space_of(user: &User) -> u64 {
    user.memberships[0].space_id
}

/// Have a nano give a task to a new subagent, in a run that's over by the time it starts.
pub async fn hand_off(nano: &Nano, name: &str, task: &str) -> laravel::Result<Subagent> {
    let mut run = create!(Run {
        nano: nano,
        user_id: nano.creator_id,
        trigger: Trigger::Message,
        status: RunStatus::Running,
        prompt: "Have someone do it",
        prompt_saved: true,
        chain: laravel::str::uuid7().to_string(),
        attempts: 1,
    })
    .await?;
    let subagent = subagents::start(nano, run.id, "call", name, SubagentKind::General, task).await?;
    update!(run {
        status: RunStatus::Completed
    })
    .await?;

    Ok(subagent)
}

/// Wait until a nano has finished everything it was asked to do.
pub async fn settle(nano: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..LOOKS {
        if !runner.is_active(nano.id) {
            return Ok(());
        }

        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }

    panic!("the nano never finished");
}

/// Wait until no nano has anything left to do, whoever they pass it on to.
pub async fn settle_all() -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..LOOKS {
        let is_busy = Run::query()
            .filter(Run::status.is_in([RunStatus::Queued, RunStatus::Running]))
            .exists()
            .await?;
        let nanos = Nano::query().get().await?;

        if !is_busy && !nanos.iter().any(|nano| runner.is_active(nano.id)) {
            return Ok(());
        }

        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }

    let left: Vec<_> = Run::query()
        .get()
        .await?
        .into_iter()
        .map(|run| (run.id, run.nano_id, run.status, run.error))
        .collect();

    panic!("the nanos never finished: {left:?}");
}

/// A meeting that a nano heard for someone, written up long ago.
pub async fn hear(nano: &Nano, user: &User, said: &str) -> laravel::Result<()> {
    let run = create!(Run {
        nano: nano,
        user_id: user.id,
        trigger: Trigger::Meeting,
        status: RunStatus::Completed,
        prompt: "The Zoom meeting is over",
        prompt_saved: true,
        chain: laravel::str::uuid7().to_string(),
        attempts: 1,
    })
    .await?;
    let file = uploads::keep_bytes(nano, "Meeting 2026-05-04 10.00.md", said.as_bytes().to_vec()).await?;

    uploads::attach(nano, &run, &[file]).await
}

/// Let someone into a space, without an invite.
pub async fn join(user: &User, space_id: u64) -> laravel::Result<()> {
    create!(SpaceMember {
        space_id: space_id,
        user: user,
        role: Role::Member,
    })
    .await?;

    Ok(())
}

/// Someone's login, for what only saves with one that still counts.
pub const fn login() -> Login {
    Login::without_device()
}

/// One that was logged out meanwhile.
pub fn ended_login() -> Login {
    Login::on(0)
}
