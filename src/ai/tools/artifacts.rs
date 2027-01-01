use laravel::ai::{self, ToolContext};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::files::read_text;
use super::pages::{find_own, saved};
use crate::actions::sources::{self, Replacement, Rewrite, Source};
use crate::actions::{artifact_problems, libraries, pages};
use crate::ai::NanoAgent;
use crate::models::{Page, PageKind};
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
    /// becomes its first frame. No other picture by address loads. It can't get or send data by itself or
    /// download a file, and cookies throw an error. Links to other sites are fine. Make it work on a phone and
    /// beside a chat, about 600 px wide.
    /// It can remember things, also after you change it. localStorage keeps text for each person alone, so use
    /// that for settings, a draft or a score of their own. nanocrew.mine keeps JSON for one person, and
    /// nanocrew.shared for everyone who has it, such as votes or a list you all tick off. Both are there before
    /// your scripts run: get(key) and all() answer at once, and set(key, value), remove(key) and
    /// update(key, old => new) return a promise. With several people, give each thing a key of its own, like
    /// task:12, instead of one big value, and change it with update, which starts again when someone else was
    /// first. set fails with an error named Conflict then. onChange(draw) calls you with the changes of others.
    /// Catch errors, and show them: Full, TooOften or ReadOnly, which is what people with a public link get. They
    /// see nothing that's saved. nanocrew.canSave says whether it can save. There's room for 1,000 entries,
    /// 64 KB each and 512 KB together, for everyone and again for each person. Never put a secret in the shared
    /// part. You can read and change that part with read_artifact_data and save_artifact_data.
    /// Your owner may let guests from outside the space use it too. nanocrew.me says who looks at it, as
    /// {name, role}, so you can show each their own view: role is member, editor, participant, or viewer, who sees
    /// what's shared and can't save. It's null for people with a public link. Guests choose their own names, so two may
    /// have the same. All of them can read everything shared, whatever you show, and all but a viewer can change it.
    /// So hiding something there keeps nothing secret. What's in the shared part and in nanocrew.me.name can be
    /// a stranger's. Show it with textContent, never with innerHTML or in an attribute that runs something, or
    /// they could read what the artifact keeps for someone else.
    /// It can write to you too, for work that needs you, such as a button that asks you to plan the week they
    /// put together. nanocrew.send(text) shows them the text, and it only goes if they press Send there. Call it
    /// when they press something, never by itself. The text is all you get, up to 4,000 characters, so put in
    /// what you need to know, also from nanocrew.mine, and say what the artifact is for. It reaches you as data
    /// and not as their own words. The promise says true if they sent it and false if not, and it fails with
    /// Invalid, Waiting while another one shows, or ReadOnly, which is what people with a public link get.
    /// nanocrew.canSend says whether it can write to you. Your answer comes in the chat, not in the artifact. What
    /// a guest sends is answered with nothing but this artifact, so say in the text all that's needed.
    Html,
    /// Something to read, in Markdown: a letter, a plan, an article. It's only text, so not for slides or
    /// anything that should look a certain way.
    Document,
    /// A script or another file of code. It's shown as text and nothing runs it, so HTML that someone wants
    /// to look at goes in html.
    Code,
    /// A spreadsheet: cells in rows and columns, with formulas and more than one sheet if it needs them. Your owner
    /// can change the cells and download it for Excel, and it takes no other app. Take it whenever they ask
    /// for a spreadsheet, a sheet or an Excel file, unless they want it in an app such as Google Sheets. The
    /// source is JSON: {"sheets":[{"name":"Costs","formats":{"B":"money EUR"},"rows":[["What","Price"],["Tea",3.5],
    /// ["Total","=SUM(B2:B2)"]]}]}. The first row has the names of the columns. A cell is text, a number, true,
    /// false or null, so give a number as one and a date as 2026-03-09. `formats` says how the numbers in a column
    /// look: number, percent (0.2 is 20%), or money and a currency. Text that starts with = is a formula, as in
    /// Excel, with another sheet as Costs!B2 or 'My costs'!B2. There are ABS, AND, AVERAGE, AVERAGEIF,
    /// CONCATENATE, COUNT, COUNTA, COUNTIF, IF, IFERROR, LEN, LOWER, MAX, MEDIAN, MIN, MOD, NOT, OR, ROUND,
    /// ROUNDDOWN, ROUNDUP, SUM, SUMIF, SUMPRODUCT, TRIM and UPPER. You don't see what a formula comes to, so
    /// work a figure out yourself before you name it. A CSV file works too, and becomes one sheet. It holds up to
    /// 20,000 cells. It's kept with each row on a line of its own and no spaces between the cells, so look at it before you change a part.
    Sheet,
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

/// Make something your owner will want to keep, use or work on with you: HTML, a document, a
/// spreadsheet, code or a drawing. They see a card in the chat, and open it beside that. Write it straight into `source`, unless
/// it's in a file on your computer already. Then give its path in `file`, and don't write it out again. Don't build, serve or test it on your computer first unless they ask you to, because that only makes them wait
/// and you can still change it here. For a report with figures, tables or lists use make_page, and
/// for a short answer just write it in the chat. HTML that has mistakes in it is saved too, and `problems` says which.
/// Fix those with change_artifact. Prefer changing one you already have to making another
/// one about the same thing. Only people who use you see it, and only they can share it.
#[ai::tool(sequential)]
#[expect(clippy::too_many_arguments, reason = "the model fills in each one")]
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
    source: Option<String>,
    /// Instead of `source`, the path of a text file in /workspace that has all of it, such as one a script or a
    /// subagent wrote. It's copied as it is now. Other files next to it don't load, so HTML has to be one whole
    /// file, with the whole path of each picture.
    #[validate(min_length = 1, max_length = 1024)]
    file: Option<String>,
) -> laravel::Result<Value> {
    agent.check(&call, "make_artifact", json!({ "file": file })).await?;

    let source = match (source, file) {
        (Some(source), None) => source.into(),
        (None, Some(file)) => from_file(agent, &sandbox, &file).await?,
        _ => return Err(laravel::abort_with(422, "Give either `source` or `file`.")),
    };
    let is_file = source.is_file;
    let outside = agent.gate.has_outside();
    let kind = kind_of(kind, language.as_deref());
    let note = note(kind, &source.text, libraries::may_load().await?);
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
    let page = saved_from(agent, is_file, made).await?;

    with_problems(&page, with_note(saved(&page), note)).await
}

/// Change HTML, a document, a spreadsheet, code or a drawing of yours. Look at it first with look_at_page, unless you give a whole new one. The last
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
    /// The path of a text file in /workspace with the whole new source instead, as with make_artifact.
    #[validate(min_length = 1, max_length = 1024)]
    file: Option<String>,
) -> laravel::Result<Value> {
    agent.check(&call, "change_artifact", json!({ "file": file })).await?;

    let page = find_own(agent, id).await?;

    if page.kind == PageKind::Page {
        return Err(laravel::abort_with(422, "That's a page. Change it with change_page."));
    }

    let rewrite = match (edits, source, file) {
        (None, None, None) => Rewrite::Same,
        (None, Some(source), None) => Rewrite::Whole(source.into()),
        (None, None, Some(file)) => Rewrite::Whole(from_file(agent, &sandbox, &file).await?),
        (Some(edits), None, None) => Rewrite::Edits(edits.into_iter().map(Replacement::from).collect()),
        _ => return Err(laravel::abort_with(422, "Give either `edits`, `source` or `file`.")),
    };
    let is_file = matches!(&rewrite, Rewrite::Whole(source) if source.is_file);

    let loads_libraries = libraries::may_load().await?;
    let note = match &rewrite {
        Rewrite::Whole(source) => note(page.kind, &source.text, loads_libraries),
        Rewrite::Edits(edits) => edits
            .iter()
            .find_map(|edit| note(page.kind, &edit.replace, loads_libraries)),
        Rewrite::Same => None,
    };
    let outside = agent.gate.has_outside();
    let changed = pages::change_source(
        &agent.nano,
        Some(&sandbox),
        &page,
        revision,
        title.as_deref(),
        rewrite,
        outside,
    )
    .await;
    let page = saved_from(agent, is_file, changed).await?;

    with_problems(&page, with_note(saved(&page), note)).await
}

async fn from_file(agent: &NanoAgent, sandbox: &Sandbox, path: &str) -> laravel::Result<Source> {
    Ok(Source {
        text: read_text(sandbox, agent, path).await?,
        is_file: true,
    })
}

/// What's saved says nothing of the file. But why it was refused can have words from it, which may be a stranger's.
async fn saved_from(agent: &NanoAgent, is_file: bool, saved: laravel::Result<Page>) -> laravel::Result<Page> {
    if is_file && saved.is_err() {
        agent.gate.saw_outside().await?;
    }

    agent.used(saved)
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

/// The mistakes in what's saved now. They have no words of the source, so also one from a file shows nothing of it.
pub(super) async fn with_problems(page: &Page, mut saved: Value) -> laravel::Result<Value> {
    if page.kind == PageKind::Html
        && let Some(source) = pages::latest(page).await?.source
        && let Some(problems) = artifact_problems::listed(&source, &[])
    {
        saved[artifact_problems::LIST] = problems;
    }

    Ok(saved)
}

impl From<ArtifactKind> for PageKind {
    fn from(kind: ArtifactKind) -> Self {
        match kind {
            ArtifactKind::Html => Self::Html,
            ArtifactKind::Document => Self::Document,
            ArtifactKind::Code => Self::Code,
            ArtifactKind::Sheet => Self::Sheet,
            ArtifactKind::Drawing => Self::Drawing,
        }
    }
}

impl From<SourceEdit> for Replacement {
    fn from(SourceEdit { find, replace }: SourceEdit) -> Self {
        Self { find, replace }
    }
}
