use laravel::console::{Console, command};

use crate::actions::audit;
use crate::actions::sso;
use crate::models::Did;

/// Let people log in with their password again, for when the single sign-on provider doesn't work. The
/// server can keep running.
#[command("stop-requiring-sso")]
async fn stop_requiring_sso(console: &mut Console) -> laravel::Result<()> {
    let Some(setting) = sso::required().await? else {
        console.info("Single sign-on isn't required, so passwords work already.");

        return Ok(());
    };
    let name = setting.name.clone();
    sso::set_required(setting, false).await?;
    audit::by_server(Did::SsoNotRequired).save().await?;

    console.success("People can log in with their password or a passkey again.");
    console.info(format!(
        "{name} still works too. To require it again, open Settings, under Single sign-on."
    ));

    Ok(())
}
