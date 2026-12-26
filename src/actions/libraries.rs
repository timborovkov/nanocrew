//! Whether HTML that nanos make may load libraries and fonts from other sites, which whoever runs the install
//! decides for everyone.

use laravel::model::{create, update};

use super::sources;
use crate::actions::devices::Login;
use crate::models::{ArtifactSetting, PageKind, PageRevision};

async fn saved() -> laravel::Result<Option<ArtifactSetting>> {
    ArtifactSetting::query().first().await
}

pub async fn may_load() -> laravel::Result<bool> {
    Ok(saved().await?.is_none_or(|setting| setting.loads_libraries))
}

pub async fn let_load(login: &Login, may_load: bool) -> laravel::Result<()> {
    login
        .transaction(async || {
            match saved().await? {
                Some(mut setting) => {
                    update!(setting {
                        loads_libraries: may_load
                    })
                    .await?;
                }
                None => {
                    create!(ArtifactSetting {
                        loads_libraries: may_load
                    })
                    .await?;
                }
            }

            Ok(())
        })
        .await
}

/// Whether a version counts on some that this install doesn't load, so people know why it looks unfinished.
pub async fn are_missing(kind: PageKind, shown: &PageRevision) -> laravel::Result<bool> {
    match shown.source.as_deref() {
        Some(source) if kind == PageKind::Html => are_missing_in(source).await,
        _ => Ok(false),
    }
}

/// The same for any HTML, such as a file from a chat.
pub async fn are_missing_in(html: &str) -> laravel::Result<bool> {
    Ok(sources::uses_libraries(html) && !may_load().await?)
}
