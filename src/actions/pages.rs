use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use laravel::db::{self, FromRow, Json, col};
use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde::Serialize;

use super::pictures::{self, MAX_BYTES, Redrawn};
use super::sources::{self, Rewrite, Source};
use super::{artifact_problems, guest_chats, guests, page_lists};
use crate::actions::delegation::Aftermath;
use crate::actions::invites::hash;
use crate::actions::page_nanos;
use crate::actions::pins::{self, Pins};
use crate::models::{
    Block, Checked, Nano, NanoRole, NewBlock, Page, PageKind, PagePicture, PageRevision, Person, PictureSource,
    Screenshot,
};
use crate::services::feed::Feed;
use crate::services::sandbox::Sandbox;

pub const MAX_TITLE: usize = 120;

const MAX_PAGES: u64 = 100;
const MAX_BLOCKS: usize = 60;
pub const MAX_PICTURES: usize = 24;
const MAX_LIST_BLOCKS: usize = 12;
const MAX_CONTENT_BYTES: usize = 400 * 1024;

/// How large all pictures in the source of one artifact may be together. They go along with it to the browser.
const MAX_SOURCE_PICTURES: usize = 4 * 1024 * 1024;

/// How far back a page can be restored. The one that people with the link see is always kept.
const KEPT_REVISIONS: usize = 50;

/// How many pictures all the kept revisions of a page may use together.
const KEPT_PICTURES: usize = 60;

/// How long the sources of all its kept revisions may be together.
const KEPT_BYTES: u64 = 5 * 1024 * 1024;

/// What to do with one part of a page.
pub enum Edit {
    Replace(usize, Vec<NewBlock>),
    /// Zero is the top of the page.
    InsertAfter(usize, Vec<NewBlock>),
    Remove(usize),
}

impl Edit {
    pub fn blocks(&self) -> &[NewBlock] {
        match self {
            Self::Replace(_, blocks) | Self::InsertAfter(_, blocks) => blocks,
            Self::Remove(_) => &[],
        }
    }
}

pub enum Content {
    Same,
    Whole(Vec<NewBlock>),
    Edits(Vec<Edit>),
}

/// What a new revision says.
enum Body {
    Blocks(Vec<Drawn>),
    /// With the pictures it names by their path, which get a key when they're kept.
    Source(String, HashMap<String, Redrawn>),
}

/// A block on its way to a page.
enum Drawn {
    Ready(Block),
    Picture {
        picture: Redrawn,
        alt: String,
        caption: Option<String>,
    },
}

/// What tells which revisions can go.
#[derive(FromRow)]
struct Kept {
    id: u64,
    number: u32,
    #[db(json)]
    pictures: Vec<String>,
    /// How long its source is.
    bytes: u64,
}

/// A revision, as the list of versions shows it.
#[derive(FromRow, Serialize)]
pub struct Version {
    pub number: u32,
    restored_from: Option<u32>,
    #[serde(rename = "saved_at")]
    created_at: Timestamp,
}

/// A nano's pages, as the chat and the panel show them.
#[derive(Serialize)]
pub struct Listed {
    pub id: u64,
    pub kind: PageKind,
    pub language: Option<String>,
    pub title: String,
    /// Whether whoever looks has it in their list.
    pub pinned: bool,
    pub shared: bool,
    pub saved_at: String,
    /// Whether another nano made it, so it's only here for its card.
    pub is_others: bool,
    /// Only for the ones with a card in the chat, because this goes along each time the chat loads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<Vec<Block>>,
}

/// The ones changed last come first.
pub async fn of(nano_id: u64) -> laravel::Result<Vec<Page>> {
    Page::query()
        .filter(Page::nano_id.eq(nano_id))
        .order_by(Page::saved_at.desc())
        .order_by(Page::id.desc())
        .get()
        .await
}

/// A nano's pages, as someone sees them: what they pinned first. `carded` are the ones that the chat names, as in
/// `Chat::pages`. The nano may have changed some that other nanos made, which come last.
pub async fn list(nano: &Nano, viewer: impl Into<Person>, carded: &HashMap<u64, bool>) -> laravel::Result<Vec<Listed>> {
    let mut pages = of(nano.id).await?;
    let pins = pins::of(viewer).await?;
    pages.sort_by_key(|page| pins.page(page.id).unwrap_or(u32::MAX));
    let own: HashSet<u64> = pages.iter().map(|page| page.id).collect();

    if carded.keys().any(|id| !own.contains(id)) {
        let others = in_space(nano.space_id, carded).await?;
        pages.extend(others.into_iter().filter(|page| !own.contains(&page.id)));
    }

    Ok(pages
        .into_iter()
        .map(|page| listed(page, &pins, carded, &[nano.id]))
        .collect())
}

/// The pages that a group's chat names, made by any nano of its space.
pub async fn list_carded(
    space_id: u64,
    nano_ids: &[u64],
    viewer: impl Into<Person>,
    carded: &HashMap<u64, bool>,
) -> laravel::Result<Vec<Listed>> {
    let pages = in_space(space_id, carded).await?;
    let pins = pins::of(viewer).await?;

    Ok(pages
        .into_iter()
        .map(|page| listed(page, &pins, carded, nano_ids))
        .collect())
}

async fn in_space(space_id: u64, carded: &HashMap<u64, bool>) -> laravel::Result<Vec<Page>> {
    let mut pages = Page::query()
        .filter(Page::id.is_in(carded.keys().copied()))
        .with(Page::nano)
        .order_by(Page::id.asc())
        .get()
        .await?;
    pages.retain(|page| page.nano.space_id == space_id);

    Ok(pages)
}

/// `of` are the nanos whose chat it is.
fn listed(page: Page, pins: &Pins, carded: &HashMap<u64, bool>, of: &[u64]) -> Listed {
    let preview = carded
        .get(&page.id)
        .is_some_and(|is_made| *is_made)
        .then(|| match page.kind {
            PageKind::Page => Block::preview(&page.preview.0),
            // A source was cut to size when it was saved...
            PageKind::Document | PageKind::Code | PageKind::Sheet => page.preview.0,
            // It may have come from a backup, and nobody asked for it yet...
            PageKind::Drawing => match page.preview.0.as_slice() {
                [Block::Text { text }] => sources::preview(page.kind, text),
                _ => Vec::new(),
            },
            // One from when it was kept as code still has the start of that...
            PageKind::Html => Vec::new(),
        });

    Listed {
        preview,
        is_others: !of.contains(&page.nano_id),
        id: page.id,
        kind: page.kind,
        language: page.language,
        shared: page.share_key.is_some(),
        title: page.title,
        pinned: pins.page(page.id).is_some(),
        saved_at: page.saved_at.to_string(),
    }
}

pub async fn revision(page: &Page, number: u32) -> laravel::Result<Option<PageRevision>> {
    PageRevision::query()
        .filter(PageRevision::page_id.eq(page.id))
        .filter(PageRevision::number.eq(number))
        .first()
        .await
}

/// Newest first.
pub async fn versions(page: &Page) -> laravel::Result<Vec<Version>> {
    db::table("page_revisions")
        .select(["number", "restored_from", "created_at"])
        .filter(col("page_id").eq(page.id))
        .order_by(col("number").desc())
        .get()
        .await
}

pub async fn latest(page: &Page) -> laravel::Result<PageRevision> {
    revision(page, page.revision).await?.ok_or_else(|| laravel::abort(404))
}

/// Make a page. `outside` says whether its nano had read something from outside by then.
pub async fn make(
    nano: &Nano,
    sandbox: &Sandbox,
    title: &str,
    blocks: Vec<NewBlock>,
    outside: bool,
) -> laravel::Result<Page> {
    let title = titled(title)?;
    let drawn = draw(nano, Some(sandbox), None, blocks).await?;
    fit(&drawn)?;

    add(
        nano,
        PageKind::Page,
        None,
        &title,
        (Body::Blocks(drawn), outside),
        outside,
    )
    .await
}

/// Make anything that isn't a page, from its source. A title is its nano's own, also when the source is a file.
pub async fn make_source(
    nano: &Nano,
    sandbox: &Sandbox,
    kind: PageKind,
    language: Option<&str>,
    title: &str,
    source: impl Into<Source>,
    outside: bool,
) -> laravel::Result<Page> {
    let title = titled(title)?;
    let language = sources::language(kind, language).map_err(refused)?;
    let Source { text, is_file } = source.into();
    let source = sources::tidy(kind, text);
    sources::check(kind, &source).map_err(refused)?;

    let drawn = draw_named(nano, Some(sandbox), kind, &source).await?;

    add(
        nano,
        kind,
        language,
        &title,
        (Body::Source(source, drawn), outside || is_file),
        outside,
    )
    .await
}

async fn add(
    nano: &Nano,
    kind: PageKind,
    language: Option<String>,
    title: &str,
    (body, body_outside): (Body, bool),
    outside: bool,
) -> laravel::Result<Page> {
    let page = db::transaction(async |_tx| {
        // Its nano may have been deleted while the pictures were drawn...
        let nano = Nano::find_or_fail(nano.id).await?;

        if Page::query().filter(Page::nano_id.eq(nano.id)).count().await? >= MAX_PAGES {
            return Err(refused(format!(
                "You have {MAX_PAGES} pages and other artifacts, which is the most. Change one of them, or ask \
                 your owner to delete some."
            )));
        }

        let mut page = create!(Page {
            nano: &nano,
            kind: kind,
            language: language,
            title: title,
            titled_after_outside: outside,
            revision: 0,
            preview: Json(Vec::new()),
            saved_at: laravel::now().timestamp(),
        })
        .await?;

        save(&mut page, body, body_outside, None).await?;

        Ok(page)
    })
    .await?;

    announce(&page).await?;

    Ok(page)
}

/// Change a page its nano looked at. `seen` is the revision it read, so it never writes over something
/// it doesn't know about.
pub async fn change(
    nano: &Nano,
    sandbox: Option<&Sandbox>,
    page: &Page,
    seen: u32,
    title: Option<&str>,
    content: Content,
    outside: bool,
) -> laravel::Result<Page> {
    let old = seen_last(page, seen).await?;

    let (drawn, outside) = match content {
        Content::Same => (None, outside),
        Content::Whole(blocks) => (Some(draw(nano, sandbox, Some(page), blocks).await?), outside),
        // What stays was written by whoever wrote it...
        Content::Edits(edits) => (
            Some(edit(nano, sandbox, page, old.blocks.0, edits).await?),
            outside || old.outside,
        ),
    };

    if let Some(drawn) = &drawn {
        fit(drawn)?;
    }

    amend(
        page,
        Some(nano),
        seen,
        title,
        drawn.map(|drawn| (Body::Blocks(drawn), outside)),
        outside,
    )
    .await
}

/// Change anything that isn't a page. `seen` means the same as for one.
pub async fn change_source(
    nano: &Nano,
    sandbox: Option<&Sandbox>,
    page: &Page,
    seen: u32,
    title: Option<&str>,
    rewrite: Rewrite,
    outside: bool,
) -> laravel::Result<Page> {
    let old = seen_last(page, seen).await?;

    let (source, outside, body_outside) = match rewrite {
        Rewrite::Same => (None, outside, outside),
        Rewrite::Whole(Source { text, is_file }) => (Some(text), outside, outside || is_file),
        // What stays was written by whoever wrote it...
        Rewrite::Edits(edits) => {
            let source = sources::edit(old.source.unwrap_or_default(), &edits).map_err(refused)?;

            let outside = outside || old.outside;

            (Some(source), outside, outside)
        }
    };

    let source = source.map(|source| sources::tidy(page.kind, source));

    let body = match source {
        Some(source) => {
            sources::check(page.kind, &source).map_err(refused)?;
            let drawn = draw_named(nano, sandbox, page.kind, &source).await?;

            Some((Body::Source(source, drawn), body_outside))
        }
        None => None,
    };

    amend(page, Some(nano), seen, title, body, outside).await
}

/// Save the cells that a person changed in a spreadsheet, as its newest revision. What stays was written by whoever
/// wrote it, so it's from outside if it was before, and always if a guest changed it.
pub async fn change_cells(page: &Page, seen: u32, source: String, outside: bool) -> laravel::Result<()> {
    let old = seen_last(page, seen).await?;
    let source = sources::tidy(page.kind, source);
    sources::check(page.kind, &source).map_err(refused)?;

    amend(
        page,
        None,
        seen,
        None,
        Some((Body::Source(source, HashMap::new()), old.outside || outside)),
        outside,
    )
    .await?;

    Ok(())
}

/// The newest revision, if that's the one its nano read.
async fn seen_last(page: &Page, seen: u32) -> laravel::Result<PageRevision> {
    match revision(page, seen).await? {
        Some(old) if seen == page.revision => Ok(old),
        _ => Err(changed_meanwhile()),
    }
}

async fn amend(
    page: &Page,
    by: Option<&Nano>,
    seen: u32,
    title: Option<&str>,
    body: Option<(Body, bool)>,
    outside: bool,
) -> laravel::Result<Page> {
    let title = title.map(titled).transpose()?;

    let page = db::transaction(async |_tx| {
        let mut page = Page::find(page.id).await?.ok_or_else(|| laravel::abort(404))?;

        if page.revision != seen {
            return Err(changed_meanwhile());
        }

        // Its pictures may have taken a while, and people may have taken this from it since...
        if let Some(nano) = by
            && page_nanos::role(&page, nano).await? < NanoRole::Editor
        {
            return Err(laravel::abort_with(
                403,
                "You may only look at that now, so nothing was saved.",
            ));
        }

        if let Some(title) = title.as_deref().filter(|title| *title != page.title) {
            update!(page {
                title: title,
                titled_after_outside: outside,
            })
            .await?;
        }

        if let Some((body, body_outside)) = body {
            save(&mut page, body, body_outside, None).await?;
        }

        Ok(page)
    })
    .await?;

    announce(&page).await?;

    Ok(page)
}

/// Bring back what a page said before, as its newest revision. Nothing in between is lost.
pub async fn restore(page: &Page, number: u32) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        let mut page = Page::find(page.id).await?.ok_or_else(|| laravel::abort(404))?;
        let old = revision(&page, number).await?.ok_or_else(|| laravel::abort(404))?;

        if number == page.revision {
            return Ok(());
        }

        let body = match old.source {
            Some(source) => {
                sources::check(page.kind, &source).map_err(refused)?;

                Body::Source(source, HashMap::new())
            }
            None => Body::Blocks(old.blocks.0.into_iter().map(Drawn::Ready).collect()),
        };

        save(&mut page, body, old.outside, Some(number)).await
    })
    .await?;

    announce(page).await
}

/// What some of the artifacts in a nano's space are called, by id.
pub async fn titles(nano: &Nano, ids: Vec<u64>) -> laravel::Result<HashMap<u64, String>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }

    let pages = Page::query().filter(Page::id.is_in(ids)).with(Page::nano).get().await?;

    Ok(pages
        .into_iter()
        .filter(|page| page.nano.space_id == nano.space_id)
        .map(|page| (page.id, page.title))
        .collect())
}

/// What its owner calls it, which is also what people with the link see from then on.
pub async fn rename(page: &Page, title: &str) -> laravel::Result<()> {
    let title = titled(title)?;
    let title = title.as_str();
    let mut page = page.clone();
    let shared = page.shared_revision.map(|_| title);

    update!(page {
        title: title,
        titled_after_outside: false,
        shared_title: shared,
    })
    .await?;

    announce(&page).await
}

pub async fn delete(page: Page) -> laravel::Result<()> {
    let gone = page.clone();
    let aftermath = db::transaction(async |_tx| record_delete(page).await).await?;

    end_deleted(&gone, aftermath).await
}

/// The part of `delete` that belongs in a transaction. Give what it returns to `end_deleted` once that's done.
pub(super) async fn record_delete(page: Page) -> laravel::Result<Aftermath> {
    let aftermath = guests::page_goes(page.id).await?;
    page.delete().await?;
    guest_chats::sweep().await?;

    Ok(aftermath)
}

pub(super) async fn end_deleted(page: &Page, aftermath: Aftermath) -> laravel::Result<()> {
    aftermath.carry_out().await?;
    let nano = Nano::find_or_fail(page.nano_id).await?;
    // Guests have it open too, and only hear about it itself...
    laravel::resolve::<Feed>().await?.guests_changed(nano.space_id, page.id);

    tell(&nano).await
}

/// Add a revision, in the caller's transaction.
async fn save(page: &mut Page, body: Body, outside: bool, restored_from: Option<u32>) -> laravel::Result<()> {
    let (drawn, source) = match body {
        Body::Blocks(drawn) => (drawn, None),
        Body::Source(source, pictures) => (Vec::new(), Some(keep_named(page, source, pictures).await?)),
    };
    let mut blocks = Vec::with_capacity(drawn.len());

    for part in drawn {
        blocks.push(match part {
            Drawn::Ready(block) => block,
            Drawn::Picture { picture, alt, caption } => {
                let picture = keep(page, picture).await?;

                Block::Picture {
                    picture: picture.key,
                    width: picture.width,
                    height: picture.height,
                    alt,
                    caption,
                }
            }
        });
    }

    let number = page.revision + 1;
    let preview = match &source {
        Some(source) => sources::preview(page.kind, source),
        None => Block::preview(&blocks),
    };
    let used: Vec<String> = match &source {
        Some(source) if page.kind == PageKind::Html => sources::picture_keys(source),
        _ => blocks.iter().filter_map(Block::picture).map(str::to_owned).collect(),
    };

    create!(PageRevision {
        page_id: page.id,
        number: number,
        blocks: Json(blocks),
        source: source,
        pictures: Json(used),
        outside: outside,
        restored_from: restored_from,
    })
    .await?;

    update!(page {
        revision: number,
        preview: Json(preview),
        saved_at: laravel::now().timestamp(),
    })
    .await?;
    artifact_problems::start_over(page).await?;

    prune(page).await
}

/// Said where its nano works for a guest, who gets nothing from its computer.
fn no_files() -> laravel::Error {
    refused("You have no computer here, so you can't put a picture from it in. Leave it out.".to_owned())
}

/// Read and draw the pictures that HTML names by where they are on its nano's computer.
async fn draw_named(
    nano: &Nano,
    sandbox: Option<&Sandbox>,
    kind: PageKind,
    source: &str,
) -> laravel::Result<HashMap<String, Redrawn>> {
    if kind != PageKind::Html {
        return Ok(HashMap::new());
    }

    let paths: BTreeSet<&str> = sources::workspace_pictures(source)
        .into_iter()
        .map(|at| &source[at])
        .collect();

    if paths.len() + sources::picture_keys(source).len() > MAX_PICTURES {
        return Err(too_many_named());
    }

    let mut drawn = HashMap::with_capacity(paths.len());

    for path in paths {
        let sandbox = sandbox.ok_or_else(no_files)?;
        let bytes = sandbox
            .read_file(&nano.sandbox, sources::in_workspace(path), MAX_BYTES)
            .await?;
        let picture = pictures::redraw(bytes)
            .await
            .map_err(|error| refused(format!("{path}: {error}")))?;

        drawn.insert(path.to_owned(), picture);
    }

    Ok(drawn)
}

/// Keep those pictures, and put their keys in the source. From then on it doesn't matter what happens to the
/// files.
async fn keep_named(page: &Page, mut source: String, pictures: HashMap<String, Redrawn>) -> laravel::Result<String> {
    if page.kind != PageKind::Html {
        return Ok(source);
    }

    let mut keys = HashMap::with_capacity(pictures.len());

    for (path, picture) in pictures {
        keys.insert(path, keep(page, picture).await?.key);
    }

    // From the end, so the places before it stay where they are...
    for at in sources::workspace_pictures(&source).into_iter().rev() {
        if let Some(key) = keys.get(&source[at.clone()]) {
            source.replace_range(at, &sources::picture(key));
        }
    }

    sources::check(page.kind, &source).map_err(refused)?;

    let used = sources::picture_keys(&source);
    let kept = named(page.id, &used).await?;

    if kept.len() < used.len() {
        return Err(refused(
            "It names a picture by a key that this artifact doesn't have. Give the picture's path in /workspace/."
                .to_owned(),
        ));
    }

    if kept.len() > MAX_PICTURES {
        return Err(too_many_named());
    }

    if kept.iter().map(|picture| picture.image.len()).sum::<usize>() > MAX_SOURCE_PICTURES {
        return Err(refused(format!(
            "Its pictures are over {} MB together. Make them smaller, or use fewer.",
            MAX_SOURCE_PICTURES / 1024 / 1024
        )));
    }

    Ok(source)
}

async fn named(page_id: u64, keys: &[String]) -> laravel::Result<Vec<PagePicture>> {
    if keys.is_empty() {
        return Ok(Vec::new());
    }

    PagePicture::query()
        .filter(PagePicture::page_id.eq(page_id))
        .filter(PagePicture::key.is_in(keys.to_vec()))
        .get()
        .await
}

/// The pictures in a source by their keys, as addresses that hold all of them. The frame that shows HTML
/// can't load any from us.
pub async fn inlined(revision: &PageRevision) -> laravel::Result<BTreeMap<String, String>> {
    if revision.source.is_none() {
        return Ok(BTreeMap::new());
    }

    let kept = named(revision.page_id, &revision.pictures.0).await?;

    Ok(kept
        .into_iter()
        .map(|picture| {
            let data = BASE64_STANDARD.encode(&picture.image);

            (picture.key, format!("data:{};base64,{data}", picture.media_type))
        })
        .collect())
}

/// The page may have the same picture from before, and then it isn't kept twice.
async fn keep(page: &Page, picture: Redrawn) -> laravel::Result<PagePicture> {
    let digest = hash(&picture.bytes);

    let kept = PagePicture::query()
        .filter(PagePicture::page_id.eq(page.id))
        .filter(PagePicture::digest.eq(&digest))
        .first()
        .await?;

    match kept {
        Some(kept) => Ok(kept),
        None => {
            create!(PagePicture {
                page_id: page.id,
                key: laravel::str::random(sources::PICTURE_KEY),
                digest: digest,
                media_type: picture.media_type,
                width: picture.width,
                height: picture.height,
                image: picture.bytes,
            })
            .await
        }
    }
}

/// Forget the oldest revisions once there are too many, and the pictures only they used.
async fn prune(page: &Page) -> laravel::Result<()> {
    let revisions: Vec<Kept> = db::table("page_revisions")
        .select(["id", "number", "pictures"])
        .add_select([db::raw!("coalesce(length(cast(source as blob)), 0)").alias("bytes")])
        .filter(col("page_id").eq(page.id))
        .order_by(col("number").desc())
        .get()
        .await?;
    let is_held = |number: u32| number == page.revision || Some(number) == page.shared_revision;

    // The ones that have to stay count first...
    let (held, rest): (Vec<_>, Vec<_>) = revisions.into_iter().partition(|revision| is_held(revision.number));
    let mut used = HashSet::new();
    let mut count = 0;
    let mut length = 0;
    let mut over = Vec::new();
    let mut is_full = false;

    for Kept {
        id,
        number,
        pictures,
        bytes,
    } in held.into_iter().chain(rest)
    {
        let with: HashSet<String> = used.iter().cloned().chain(pictures).collect();

        length += bytes;
        is_full |= !is_held(number) && (count >= KEPT_REVISIONS || with.len() > KEPT_PICTURES || length > KEPT_BYTES);

        if is_full {
            over.push(id);
        } else {
            used = with;
            count += 1;
        }
    }

    if !over.is_empty() {
        PageRevision::query()
            .filter(PageRevision::id.is_in(over))
            .delete()
            .await?;
    }

    PagePicture::query()
        .filter(PagePicture::page_id.eq(page.id))
        .filter(PagePicture::key.is_not_in(used.into_iter().collect::<Vec<_>>()))
        .delete()
        .await?;

    Ok(())
}

/// Check blocks and draw their pictures. This can take a while, so it's done before anything is locked.
async fn draw(
    nano: &Nano,
    sandbox: Option<&Sandbox>,
    page: Option<&Page>,
    blocks: Vec<NewBlock>,
) -> laravel::Result<Vec<Drawn>> {
    let pictures = blocks.iter().filter(|block| block.is_picture()).count();

    if blocks.len() > MAX_BLOCKS || pictures > MAX_PICTURES {
        return Err(too_many());
    }

    let mut drawn = Vec::with_capacity(blocks.len());

    for (index, block) in blocks.into_iter().enumerate() {
        let explain = |reason: &str| refused(format!("Block {}: {reason}", index + 1));

        drawn.push(match block.check().map_err(|reason| explain(&reason))? {
            Checked::Ready(block) => {
                let block = page_lists::bind(nano.space_id, block).await?;

                Drawn::Ready(block.map_err(|reason| explain(&reason))?)
            }
            Checked::Picture { source, alt, caption } => {
                let bytes = match source {
                    PictureSource::Workspace(path) => {
                        let sandbox = sandbox.ok_or_else(no_files)?;

                        sandbox.read_file(&nano.sandbox, &path, MAX_BYTES).await?
                    }
                    PictureSource::Screenshot(_) if sandbox.is_none() => return Err(no_files()),
                    PictureSource::Screenshot(id) => {
                        let screenshot = Screenshot::find(id).await?;

                        screenshot
                            .filter(|screenshot| screenshot.nano_id == nano.id)
                            .ok_or_else(|| explain("You have no screenshot with that number."))?
                            .image
                    }
                    PictureSource::Kept(key) => {
                        let kept = kept(page, &key)
                            .await?
                            .ok_or_else(|| explain("This page has no such picture."))?;

                        drawn.push(Drawn::Ready(Block::Picture {
                            picture: kept.key,
                            width: kept.width,
                            height: kept.height,
                            alt,
                            caption,
                        }));

                        continue;
                    }
                };

                Drawn::Picture {
                    picture: pictures::redraw(bytes).await?,
                    alt,
                    caption,
                }
            }
        });
    }

    Ok(drawn)
}

async fn kept(page: Option<&Page>, key: &str) -> laravel::Result<Option<PagePicture>> {
    let Some(page) = page else { return Ok(None) };

    PagePicture::query()
        .filter(PagePicture::page_id.eq(page.id))
        .filter(PagePicture::key.eq(key))
        .first()
        .await
}

/// Every edit goes by the numbers the nano saw, so one doesn't move what the next one means.
async fn edit(
    nano: &Nano,
    sandbox: Option<&Sandbox>,
    page: &Page,
    old: Vec<Block>,
    edits: Vec<Edit>,
) -> laravel::Result<Vec<Drawn>> {
    let mut instead: BTreeMap<usize, Vec<Drawn>> = BTreeMap::new();
    let mut after: BTreeMap<usize, Vec<Drawn>> = BTreeMap::new();
    let added = edits.iter().map(|edit| edit.blocks().len());

    if added.sum::<usize>() > MAX_BLOCKS {
        return Err(too_many());
    }

    for change in edits {
        let (number, blocks, inserts) = match change {
            Edit::Replace(number, blocks) if blocks.is_empty() => {
                return Err(refused(format!("Say what to put in place of block {number}.")));
            }
            Edit::Replace(number, blocks) => (number, blocks, false),
            Edit::Remove(number) => (number, Vec::new(), false),
            Edit::InsertAfter(number, blocks) => (number, blocks, true),
        };

        if number > old.len() || (number == 0 && !inserts) {
            return Err(refused(format!("This page has no block {number}.")));
        }

        let drawn = draw(nano, sandbox, Some(page), blocks).await?;

        if inserts {
            after.entry(number).or_default().extend(drawn);
        } else if instead.insert(number, drawn).is_some() {
            return Err(refused(format!("Change block {number} only once.")));
        }
    }

    let mut blocks = after.remove(&0).unwrap_or_default();

    for (index, block) in old.into_iter().enumerate() {
        blocks.extend(
            instead
                .remove(&(index + 1))
                .unwrap_or_else(|| vec![Drawn::Ready(block)]),
        );
        blocks.extend(after.remove(&(index + 1)).unwrap_or_default());
    }

    Ok(blocks)
}

fn fit(drawn: &[Drawn]) -> laravel::Result<()> {
    if drawn.is_empty() {
        return Err(refused("A page needs at least one block.".to_owned()));
    }

    let pictures = drawn.iter().filter(|part| match part {
        Drawn::Ready(block) => block.picture().is_some(),
        Drawn::Picture { .. } => true,
    });

    if drawn.len() > MAX_BLOCKS || pictures.count() > MAX_PICTURES {
        return Err(too_many());
    }

    let lists = drawn
        .iter()
        .filter(|part| matches!(part, Drawn::Ready(block) if block.list().is_some()));

    if lists.count() > MAX_LIST_BLOCKS {
        return Err(refused(format!(
            "A page holds up to {MAX_LIST_BLOCKS} blocks that show a list."
        )));
    }

    let mut bytes = 0;

    for part in drawn {
        if let Drawn::Ready(block) = part {
            bytes += serde_json::to_vec(block)?.len();
        }
    }

    if bytes > MAX_CONTENT_BYTES {
        return Err(refused("That's too much for one page. Split it up.".to_owned()));
    }

    Ok(())
}

fn titled(title: &str) -> laravel::Result<String> {
    let title = in_one_line(title);

    if title.is_empty() || title.chars().count() > MAX_TITLE {
        return Err(refused(format!("Give it a title of up to {MAX_TITLE} characters.")));
    }

    Ok(title)
}

/// A title without line breaks, which could pass for lines of the app's own.
pub fn in_one_line(title: &str) -> String {
    title.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn too_many() -> laravel::Error {
    refused(format!(
        "A page holds up to {MAX_BLOCKS} blocks, and up to {MAX_PICTURES} of them can be pictures."
    ))
}

fn too_many_named() -> laravel::Error {
    refused(format!("HTML holds up to {MAX_PICTURES} pictures."))
}

fn changed_meanwhile() -> laravel::Error {
    laravel::abort_with(
        409,
        "It changed since you looked at it. Look again with look_at_page, then change it.",
    )
}

fn refused(reason: String) -> laravel::Error {
    laravel::abort_with(422, reason)
}

pub(super) async fn announce(page: &Page) -> laravel::Result<()> {
    let (nano, page_id) = (Nano::find_or_fail(page.nano_id).await?, page.id);

    // What a guest changes is one transaction with the look at whether they still may...
    db::after_commit(async move || {
        laravel::resolve::<Feed>().await?.page_changed(nano.space_id, page_id);

        tell(&nano).await
    })
    .await
}

async fn tell(nano: &Nano) -> laravel::Result<()> {
    laravel::resolve::<Feed>().await?.changed(nano);

    Ok(())
}
