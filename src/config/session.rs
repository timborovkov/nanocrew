use laravel::config::session::{Driver, Session};
use laravel::config::{self, Env};

/// Without a choice, sessions are in the database, where they can be ended.
#[config::section]
fn session(env: &Env) -> Session {
    Session {
        driver: env.get("SESSION_DRIVER").unwrap_or(Driver::Database),
        ..Session::from_env(env)
    }
}

/// A session that's all in a cookie comes back with any answer that's late, so logging out wouldn't
/// always end it.
pub fn refuse_cookies() -> laravel::Result<()> {
    if laravel::config().session.driver == Driver::Cookie {
        return Err(laravel::Error::msg(
            "Nanocrew can't keep sessions in cookies, because logging out wouldn't always end them. Remove \
             SESSION_DRIVER from the settings, or set it to database.",
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_are_in_the_database_unless_someone_chose() {
        let driver = |vars: &[(&str, &str)]| session(&Env::from_iter(vars.iter().copied())).driver;

        assert_eq!(driver(&[]), Driver::Database);
        assert_eq!(driver(&[("SESSION_DRIVER", "redis")]), Driver::Redis);
        assert_eq!(driver(&[("SESSION_DRIVER", "cookie")]), Driver::Cookie);
    }
}
