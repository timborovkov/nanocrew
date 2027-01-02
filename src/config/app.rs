use laravel::config::app::App;
use laravel::config::mail::Mail;
use laravel::config::{self, Env};

/// The framework's own default is its name, which an install that isn't from the Docker image would show.
const NAME: &str = "Nanocrew";

#[config::section]
fn app(env: &Env) -> App {
    App {
        name: env.get("APP_NAME").unwrap_or_else(|| NAME.to_owned()),
        ..App::from_env(env)
    }
}

#[config::section]
fn mail(env: &Env) -> Mail {
    let mut mail = Mail::from_env(env);

    if env.get::<String>("MAIL_FROM_NAME").is_none() && env.get::<String>("APP_NAME").is_none() {
        mail.from = mail.from.with_name(NAME);
    }

    mail
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_called_nanocrew_unless_someone_chose_a_name() {
        let names = |vars: &[(&str, &str)]| {
            let env = Env::from_iter(vars.iter().copied());

            (app(&env).name, mail(&env).from.name().map(ToOwned::to_owned))
        };
        let both = |app: &str, mail: &str| (app.to_owned(), Some(mail.to_owned()));

        assert_eq!(names(&[]), both("Nanocrew", "Nanocrew"));
        assert_eq!(names(&[("APP_NAME", "Crew")]), both("Crew", "Crew"));
        assert_eq!(names(&[("MAIL_FROM_NAME", "Post")]), both("Nanocrew", "Post"));
    }
}
