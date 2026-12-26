use laravel::ai::{self, ToolContext};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::pages::{find_own, saved};
use crate::actions::sources::{self, Replacement, Rewrite};
use crate::actions::{libraries, pages};
use crate::ai::NanoAgent;
use crate::models::PageKind;
use crate::services::sandbox::Sandbox;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    /// A web page that your owner sees and uses right beside the chat, as one whole HTML file. Take this for
    /// everything visual or interactive: slides or a presentation, an infographic, a landing page, a
    /// mock-up, a game, a calculator, and whenever they ask for HTML. Scripts and styles run. Write them in
    /// the file, and draw with CSS, SVG or a canvas where that's enough. Libraries load by their full https
    /// address from cdnjs.cloudflare.com, cdn.jsdelivr.net/npm/, unpkg.com, cdn.tailwindcss.com,
    /// code.jquery.com and cdn.plot.ly, and fonts from fonts.googleapis.com. Name an exact version.
    /// For a photo or another picture, put it in your workspace first, with save_picture if it's on the web
    /// and you have that. Then write its whole path where its address goes, as in
    /// <img src="/workspace/pictures/a.png">, and it's saved with the artifact. Never write a picture out as
    /// base64. That's for PNG, JPEG, GIF and WebP, up to 24 pictures and 4 MB together, and an animation
    /// becomes its first frame. No other picture by address loads. It can't get or send data, download a
    /// file or remember something for the next time, and localStorage and cookies throw an error. Links to
    /// other sites are fine. Make it work on a phone and beside a chat, about 600 px wide.
    Html,
    /// Something to read, in Markdown: a letter, a plan, an article. It's only text, so not for slides or
    /// anything that should look a certain way.
    Document,
    /// A script or another file of code. It's shown as text and nothing runs it, so HTML that someone wants
    /// to look at goes in html.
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

/// Make something your owner will want to keep, use or work on with you: HTML, a document, code or a
/// drawing. They see a card in the chat, and open it beside that. Write it straight into `source`. Don't
/// build, serve or test it on your computer first unless they ask you to, because that only makes them wait
/// and you can still change it here. For figures, tables or lists use make_page, and
/// for a short answer just write it in the chat. Prefer changing one you already have to making another
/// one about the same thing. Only people who use you see it, and only they can share it.
#[ai::tool(sequential)]
pub async fn make_artifact(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// What it is, in a few words.
    #[validate(min_length = 1, max_length = 120)]
    title: String,
    kind: ArtifactKind,
    /// What code is written in, such as python. Leave it out for anything else.
    language: Option<String>,
    /// All of it, up to 200 KB without the pictures it names.
    #[validate(min_length = 1)]
    source: String,
) -> laravel::Result<Value> {
    agent.check(&call, "make_artifact", json!({})).await?;

    let outside = agent.gate.has_outside();
    let kind = kind_of(kind, language.as_deref());
    let note = note(kind, &source, libraries::may_load().await?);
    let made = pages::make_source(
        &agent.nano,
        &sandbox,
        kind,
        language.as_deref(),
        &title,
        source,
        outside,
    )
    .await;
    let page = agent.used(made)?;

    Ok(with_note(saved(&page), note))
}

/// Change HTML, a document, code or a drawing of yours. Look at it first with look_at_page. The last
/// versions are kept, up to 50 of them or 5 MB, so your owner can go back. A picture that's saved with HTML
/// is picture: and a key in its source. Leave that as it is to keep the picture, or write the path of another.
#[ai::tool(sequential)]
#[expect(clippy::too_many_arguments, reason = "the model fills in each one")]
pub async fn change_artifact(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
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

    let loads_libraries = libraries::may_load().await?;
    let note = match &rewrite {
        Rewrite::Whole(source) => note(page.kind, source, loads_libraries),
        Rewrite::Edits(edits) => edits
            .iter()
            .find_map(|edit| note(page.kind, &edit.replace, loads_libraries)),
        Rewrite::Same => None,
    };
    let outside = agent.gate.has_outside();
    let changed = pages::change_source(
        &agent.nano,
        &sandbox,
        &page,
        revision,
        title.as_deref(),
        rewrite,
        outside,
    )
    .await;
    let page = agent.used(changed)?;

    Ok(with_note(saved(&page), note))
}

/// Some models still call it code in HTML, and then its owner would only see the code.
fn kind_of(kind: ArtifactKind, language: Option<&str>) -> PageKind {
    let is_html = language.is_some_and(|language| language.trim().eq_ignore_ascii_case("html"));

    match kind {
        ArtifactKind::Code if is_html => PageKind::Html,
        kind => kind.into(),
    }
}

/// What its nano wouldn't notice otherwise, because it doesn't see what its owner sees.
fn note(kind: PageKind, source: &str, loads_libraries: bool) -> Option<&'static str> {
    if kind != PageKind::Html {
        return None;
    }

    if !loads_libraries && sources::uses_libraries(source) {
        return Some(
            "It has a library or a font from another site. This install loads none, so that part is missing. Write \
             what it needs into the source, with change_artifact.",
        );
    }

    if sources::needs_other_sites(source) {
        return Some(
            "It has a script or a stylesheet from another site that doesn't load. If anything depends on it, load \
             that from https://cdnjs.cloudflare.com or write it into the source, with change_artifact.",
        );
    }

    sources::needs_workspace(source).then_some(
        "It names a file in /workspace/ that doesn't load. Only PNG, JPEG, GIF and WebP pictures do, each by its \
         whole path alone in quotes or in url(). Write anything else into the source with change_artifact.",
    )
}

fn with_note(mut saved: Value, note: Option<&str>) -> Value {
    if let Some(note) = note {
        saved["note"] = json!(note);
    }

    saved
}

impl From<ArtifactKind> for PageKind {
    fn from(kind: ArtifactKind) -> Self {
        match kind {
            ArtifactKind::Html => Self::Html,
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
