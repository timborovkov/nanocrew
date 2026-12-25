use laravel::ai::{self, ToolContext};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::pages::{find_own, saved};
use crate::actions::pages;
use crate::actions::sources::{Replacement, Rewrite};
use crate::ai::NanoAgent;
use crate::models::PageKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    /// Something to read, in Markdown: a letter, a plan, an article.
    Document,
    /// A script or another file of code. Nothing runs it.
    Code,
    /// A diagram, a logo or another picture, as one SVG element with an xmlns and a viewBox. It's shown on
    /// white as an image, so scripts, links, web fonts and pictures from elsewhere do nothing in it.
    /// Without patterns, masks, filters, pictures and animations it shows at once. With them, your owner
    /// has to press a button first.
    Drawing,
}

#[derive(Clone, Debug, Serialize, Deserialize, ai::Schema)]
pub struct SourceEdit {
    /// The text to replace, exactly as it is in the source. It has to appear there once.
    pub find: String,
    /// What to put in its place.
    pub replace: String,
}

/// Make something your owner will want to keep, use or work on with you: a document, code or a drawing.
/// They see a card in the chat, and open it beside that. For figures, tables or lists use make_page, and
/// for a short answer just write it in the chat. Prefer changing one you already have to making another
/// one about the same thing. Only people who use you see it, and only they can share it.
#[ai::tool(sequential)]
pub async fn make_artifact(
    agent: &NanoAgent,
    call: ToolContext,
    /// What it is, in a few words.
    #[validate(min_length = 1, max_length = 120)]
    title: String,
    kind: ArtifactKind,
    /// What code is written in, such as python. Leave it out for anything else.
    language: Option<String>,
    /// All of it, up to 200 KB.
    #[validate(min_length = 1)]
    source: String,
) -> laravel::Result<Value> {
    agent.check(&call, "make_artifact", json!({})).await?;

    let outside = agent.gate.has_outside();
    let made = pages::make_source(&agent.nano, kind.into(), language.as_deref(), &title, source, outside).await;
    let page = agent.used(made)?;

    Ok(saved(&page))
}

/// Change a document, code or a drawing of yours. Look at it first with look_at_page. The last
/// versions are kept, up to 50 of them or 5 MB, so your owner can go back.
#[ai::tool(sequential)]
pub async fn change_artifact(
    agent: &NanoAgent,
    call: ToolContext,
    /// Its id.
    id: u64,
    /// The revision you saw. If it has changed since, nothing is saved.
    revision: u32,
    /// A new title. Leave it out to keep the one it has.
    #[validate(max_length = 120)]
    title: Option<String>,
    /// Changes to parts of the source, made one after the other. Everything else stays.
    edits: Option<Vec<SourceEdit>>,
    /// The whole new source instead, if most of it changes.
    source: Option<String>,
) -> laravel::Result<Value> {
    agent.check(&call, "change_artifact", json!({})).await?;

    let page = find_own(agent, id).await?;

    if page.kind == PageKind::Page {
        return Err(laravel::abort_with(422, "That's a page. Change it with change_page."));
    }

    let rewrite = match (edits, source) {
        (Some(_), Some(_)) => return Err(laravel::abort_with(422, "Give either `edits` or `source`.")),
        (None, None) => Rewrite::Same,
        (None, Some(source)) => Rewrite::Whole(source),
        (Some(edits), None) => Rewrite::Edits(edits.into_iter().map(Replacement::from).collect()),
    };

    let outside = agent.gate.has_outside();
    let changed = pages::change_source(&page, revision, title.as_deref(), rewrite, outside).await;
    let page = agent.used(changed)?;

    Ok(saved(&page))
}

impl From<ArtifactKind> for PageKind {
    fn from(kind: ArtifactKind) -> Self {
        match kind {
            ArtifactKind::Document => Self::Document,
            ArtifactKind::Code => Self::Code,
            ArtifactKind::Drawing => Self::Drawing,
        }
    }
}

impl From<SourceEdit> for Replacement {
    fn from(SourceEdit { find, replace }: SourceEdit) -> Self {
        Self { find, replace }
    }
}
