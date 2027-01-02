//! The languages that the server itself can write down. English and what shares its file come with Nanocrew, and
//! whoever runs the install adds others.

use std::path::PathBuf;

use laravel::model::create;
use serde::Serialize;

use crate::models::{Person, SpeechPack, User};
use crate::services::feed::Feed;
use crate::services::voice::here;
use crate::services::voice::here::downloads::{self, Downloads, Progress};
use crate::services::voice::here::languages::{PACKS, Pack};

/// What Settings shows of them.
#[derive(Serialize)]
pub struct Card {
    /// The added ones, and for whoever may add some also the others.
    pub packs: Vec<PackCard>,
    pub manages: bool,
}

/// Languages that share one file, so they come and go together.
#[derive(Serialize)]
pub struct PackCard {
    pub name: &'static str,
    pub languages: Vec<&'static str>,
    /// How much is downloaded.
    pub megabytes: u64,
    /// Whether it came with Nanocrew, and stays.
    pub is_built_in: bool,
    pub is_added: bool,
    /// How far it is, if it was added and isn't ready.
    pub progress: Option<Progress>,
}

/// Nothing if this server can't write down anything itself.
pub async fn card(user: &User) -> laravel::Result<Option<Card>> {
    if here::folder().is_none() {
        return Ok(None);
    }

    let manages = User::runs_install(user.id).await?;
    let added = added().await?;
    let downloads = laravel::resolve::<Downloads>().await?;

    let packs = PACKS
        .iter()
        .map(|pack| {
            let is_added = pack.is_built_in() || added.iter().any(|added| added.name == pack.name);

            PackCard {
                name: pack.name,
                languages: pack.languages.iter().map(|language| language.name).collect(),
                megabytes: megabytes(pack),
                is_built_in: pack.is_built_in(),
                is_added,
                progress: downloads.of(pack).filter(|_| is_added),
            }
        })
        .filter(|pack| manages || pack.is_added)
        .collect();

    Ok(Some(Card { packs, manages }))
}

pub fn megabytes(pack: &Pack) -> u64 {
    pack.packed_bytes.div_ceil(1_000_000)
}

/// Add languages, or try again to get them. Whether someone may is up to the caller.
pub async fn add(pack: &'static Pack) -> laravel::Result<()> {
    if pack.is_built_in() {
        return Ok(());
    }

    SpeechPack::first_or_create(SpeechPack::name.eq(pack.name), create!(SpeechPack { name: pack.name })).await?;

    if !downloads::file_of(pack).is_file() {
        get(pack).await?;
    }

    tell().await
}

/// Remove languages, also while they're still on their way.
pub async fn remove(pack: &'static Pack) -> laravel::Result<()> {
    SpeechPack::query()
        .filter(SpeechPack::name.eq(pack.name))
        .delete()
        .await?;
    laravel::resolve::<Downloads>().await?.remove(pack)?;

    tell().await
}

/// The ones that are ready, and where their files are.
pub async fn ready() -> laravel::Result<Vec<(&'static Pack, PathBuf)>> {
    Ok(added()
        .await?
        .into_iter()
        .map(|pack| (pack, downloads::file_of(pack)))
        .filter(|(_, file)| file.is_file())
        .collect())
}

/// Whether someone added these and they're still on their way.
pub async fn is_coming(pack: &'static Pack) -> laravel::Result<bool> {
    let progress = laravel::resolve::<Downloads>().await?.of(pack);

    Ok(matches!(progress, Some(Progress::Downloading { .. })))
}

/// Get what was added and isn't there: after a restore, an update with newer files, or a download that broke off.
pub async fn complete() -> laravel::Result<()> {
    if here::folder().is_none() {
        return Ok(());
    }

    let added = added().await?;
    let downloads = laravel::resolve::<Downloads>().await?;
    downloads.sweep(&added)?;

    for pack in added {
        if !downloads::file_of(pack).is_file() && downloads.is_due(pack) {
            get(pack).await?;
        }
    }

    Ok(())
}

async fn added() -> laravel::Result<Vec<&'static Pack>> {
    let packs = SpeechPack::query().order_by(SpeechPack::id.asc()).get().await?;

    // A restored database can name one that a newer version had...
    Ok(packs.iter().filter_map(|pack| Pack::named(&pack.name)).collect())
}

async fn get(pack: &'static Pack) -> laravel::Result<()> {
    let feed = laravel::resolve::<Feed>().await?;
    let installer = User::installer().await?.map(|user| Person::from(&user));

    laravel::resolve::<Downloads>().await?.start(pack, move || {
        if let Some(installer) = installer {
            feed.person_changed(installer);
        }
    });

    Ok(())
}

/// Only whoever runs the install sees this change while it happens. The others see it with their next page.
async fn tell() -> laravel::Result<()> {
    if let Some(installer) = User::installer().await? {
        laravel::resolve::<Feed>().await?.person_changed(&installer);
    }

    Ok(())
}
