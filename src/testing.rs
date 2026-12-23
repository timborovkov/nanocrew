use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("AI_PROVIDER", "anthropic"),
            ("ANTHROPIC_API_KEY", "not-a-key"),
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("ALLOW_REGISTRATION", "false"),
            ("SIGN_UP_CODE", ""),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("DB_CONNECTION", "sqlite"),
            ("DATABASE_URL", "sqlite::memory:"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("RAILWAY_SANDBOX_TOKEN", ""),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            // Nobody has this address, so no test can reach the real one...
            ("TELEGRAM_API_URL", "https://telegram.test"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
}
