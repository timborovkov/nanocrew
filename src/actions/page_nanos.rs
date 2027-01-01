//! What other nanos may do with an artifact. All in its space may look, and the one that made it may do everything.
//! Only people decide about the rest, and a nano can't.

use std::collections::HashMap;

use laravel::db::{self, FromRow};
use laravel::model::create;
use serde::Serialize;

use crate::actions::devices::Login;
use crate::actions::pages;
use crate::models::{Nano, NanoRole, Page, PageNano};

/// Another nano in the space, for whoever decides what it may do.
#[derive(Serialize, FromRow)]
pub struct Card {
    id: u64,
    name: String,
    glyph: u32,
    color: String,
    picture: Option<String>,
    role: NanoRole,
}

/// Every other nano that's at work in the artifact's space.
pub async fn cards(page: &Page) -> laravel::Result<Vec<Card>> {
    let (page_id, maker) = (page.id, page.nano_id);

    db::query!(
        "SELECT nanos.id, nanos.name, nanos.glyph, nanos.color, nanos.picture,
            COALESCE(page_nanos.role, 'viewer') AS role FROM nanos
        LEFT JOIN page_nanos ON page_nanos.nano_id = nanos.id AND page_nanos.page_id = {page_id}
        WHERE nanos.space_id = (SELECT space_id FROM nanos WHERE id = {maker}) AND nanos.id != {maker}
            AND nanos.archived_at IS NULL
        ORDER BY nanos.name COLLATE NOCASE, nanos.id"
    )
    .select_as()
    .await
}

/// Say what another nano may do from now on. It counts at once, also for what it's doing.
pub async fn give(page: &Page, nano: &Nano, login: &Login, role: NanoRole) -> laravel::Result<()> {
    login
        .transaction(async || {
            PageNano::query()
                .filter(PageNano::page_id.eq(page.id))
                .filter(PageNano::nano_id.eq(nano.id))
                .delete()
                .await?;

            if role > NanoRole::Viewer {
                create!(PageNano {
                    page_id: page.id,
                    nano_id: nano.id,
                    role: role,
                })
                .await?;
            }

            Ok(())
        })
        .await?;

    pages::announce(page).await
}

/// What a nano of the same space may do with an artifact.
pub async fn role(page: &Page, nano: &Nano) -> laravel::Result<NanoRole> {
    let given = PageNano::query()
        .filter(PageNano::page_id.eq(page.id))
        .filter(PageNano::nano_id.eq(nano.id))
        .first()
        .await?;
    let given = given.map(|given| (page.id, given.role)).into_iter().collect();

    Ok(role_in(&given, page, nano))
}

/// What people let a nano do with the artifacts of others, by their ids.
pub async fn roles_of(nano: &Nano) -> laravel::Result<HashMap<u64, NanoRole>> {
    let given = PageNano::query().filter(PageNano::nano_id.eq(nano.id)).get().await?;

    Ok(given.into_iter().map(|given| (given.page_id, given.role)).collect())
}

pub fn role_in(given: &HashMap<u64, NanoRole>, page: &Page, nano: &Nano) -> NanoRole {
    if page.nano_id == nano.id {
        return NanoRole::Editor;
    }

    given.get(&page.id).copied().unwrap_or(NanoRole::Viewer)
}
