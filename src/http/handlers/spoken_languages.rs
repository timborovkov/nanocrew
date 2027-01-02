use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::spoken_languages;
use crate::models::{InstallPolicy, User};
use crate::services::voice::here::languages::Pack;

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct NewLanguages {
    /// Languages come in packs, so this is what one is called.
    #[validate(max_length(100))]
    pub pack: String,
}

/// Add languages that the server can write down, or try again to get them.
pub async fn store(Valid(input): Valid<NewLanguages>) -> laravel::Result<Redirect> {
    let Some(pack) = Pack::named(&input.pack) else {
        invalid!("pack" => "Nanocrew doesn’t know that language.");
    };

    spoken_languages::add(pack).await?;

    // People also add one from a chat, where they spoke it...
    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(pack): Params<String>,
) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;

    let Some(pack) = Pack::named(&pack).filter(|pack| !pack.is_built_in()) else {
        return Err(laravel::abort(404));
    };

    spoken_languages::remove(pack).await?;

    Ok(Redirect::back())
}
