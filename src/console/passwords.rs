use laravel::console::{Console, command};
use laravel::hash;

use crate::actions::audit;
use crate::actions::devices;
use crate::models::{Did, User};

/// Give someone a new password, for when they can't log in any more. It logs them out everywhere.
#[command("reset-password")]
async fn reset_password(
    /// Their email address.
    email: String,
    console: &mut Console,
) -> laravel::Result<()> {
    let user = User::query()
        .filter(User::email.eq(email.trim().to_lowercase()))
        .first()
        .await?;
    let Some(user) = user else {
        return Err(laravel::Error::msg("nobody here has that email address"));
    };
    let password = laravel::str::random(20);

    devices::end_all(&user, hash::make(&password).await?).await?;
    audit::by(&user, Did::PasswordReset).save().await?;

    console.success(format!("The new password is {password}"));
    console.info("Only this shows it. They can change it in Settings, under Login.");

    Ok(())
}
