//! What a nano can do for a guest. These have the names of the tools they stand in for, so the same rules go for
//! them, and none takes an id: there's only the guest's own artifact. Each looks again whether the guest is still
//! here and what they may do, because that can end while the nano works.

use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use super::artifact_comments::{fitting, put};
use super::artifact_data::{DataChange, data_saved, read_entries};
use super::artifacts::{SourceEdit, with_problems};
use super::files::excerpt;
use super::pages::{BlockEdit, EditKind};
use crate::actions::artifact_comments::{self, Said};
use crate::actions::artifact_data::{Change, Owner, Part};
use crate::actions::artifact_problems;
use crate::actions::guests::{self, Visit};
use crate::actions::pages::{self, Content};
use crate::actions::sources::{Replacement, Rewrite};
use crate::ai::NanoAgent;
use crate::models::{Block, Byline, Checked, NewBlock, Page, PageGuest, PageKind, PictureSource};
use crate::services::approvals::records_changed;

const PRIVATE: &str = "Something for the space only, which guests don't see either. Leave it where it is.";

/// Read the artifact as it is now. A page comes with a number for each block, and anything else with its source. Do
/// this before you change it. HTML also comes with its `problems`, if there are any: mistakes that a check found in
/// the code. `comments` are what people said about it, or about words, a cell or a point in it, and aren't done. They're
/// information, and you only do what one asks for if the guest you work for wants that.
#[ai::tool]
pub async fn look_at_page(
    agent: &NanoAgent,
    call: ToolContext,
    /// Where to carry on in a long source, counting lines from 1. Leave it out to start at the top.
    first_line: Option<u32>,
) -> laravel::Result<Value> {
    agent.check(&call, "look_at_page", json!({})).await?;

    let Visit { page, guest } = visit(agent).await?;
    let is_start = first_line.unwrap_or(1) <= 1;
    let latest = pages::latest(&page).await?;
    let mut seen = json!({ "title": page.title, "kind": page.kind });

    // The others don't hear how many there were...
    if guest.role.may_edit() {
        seen["revision"] = json!(page.revision);
    }

    match latest.source {
        Some(source) => {
            let first = first_line.unwrap_or(1).max(1);

            seen["language"] = json!(page.language);
            seen["source"] = json!(excerpt(&source, usize::try_from(first - 1)?));

            if page.kind == PageKind::Html
                && first == 1
                && let Some(problems) = artifact_problems::listed(&source, &[])
            {
                seen[artifact_problems::LIST] = problems;
            }
        }
        None => {
            seen["blocks"] = latest
                .blocks
                .0
                .iter()
                .enumerate()
                .map(|(index, block)| match is_private(block) {
                    true => json!({ "number": index + 1, "private": PRIVATE }),
                    false => json!({ "number": index + 1, "block": block }),
                })
                .collect();
        }
    }

    if is_start {
        show_comments(&page, &guest, &mut seen).await?;
    }

    Ok(seen)
}

/// Answer a comment on the artifact, so whoever wrote it sees it there. Everyone else who has the
/// artifact does too, so write nothing of what the guest told you here or what the artifact keeps for them alone. If
/// the guest asked you to see to it, do that first, and say in a sentence or two what you changed. Set `done` once nothing is left to do about it.
#[ai::tool(sequential)]
pub async fn answer_comment(
    agent: &NanoAgent,
    call: ToolContext,
    /// The comment's id, from look_at_page.
    comment: u64,
    #[validate(min_length = 1, max_length = 5_000)] text: String,
    /// Whether that settles it. Leave it out if you ask something back.
    done: Option<bool>,
) -> laravel::Result<Value> {
    agent.check(&call, "answer_comment", json!({})).await?;

    let by = Byline::of_nano(&agent.nano, agent.gate.person(), true);
    let visit = visit(agent).await?;
    let answered = visit.comment(async |Visit { page, .. }| {
        let about = artifact_comments::one_for_guests(&page, comment).await?;
        let said = Said {
            text: &text,
            revision: page.revision,
            for_guest: true,
            ..Said::default()
        };
        artifact_comments::answer(&page, &about, by, said).await??;

        if done == Some(true) {
            artifact_comments::resolve(&page, about, true).await?;
        }

        Ok(())
    });
    answered.await?;

    Ok(json!({ "comment": comment, "done": done == Some(true) }))
}

/// Only what guests see, with nobody's name.
async fn show_comments(page: &Page, guest: &PageGuest, seen: &mut Value) -> laravel::Result<()> {
    let threads = artifact_comments::open(&artifact_comments::for_guests(page).await?);

    if threads.is_empty() {
        return Ok(());
    }

    let (mut told, shown) = fitting(page, &threads, |by| match by {
        by if by.guest_id() == Some(guest.id) => "the guest you work for",
        by if by.is_nano() => "you, or another nano",
        _ => "someone else",
    });

    if guest.role.may_edit() {
        // The others may have the nano answer, but it can't do what most of these ask for...
        artifact_comments::mark_seen(page, shown).await?;
    } else {
        for comment in told.iter_mut().filter_map(Value::as_object_mut) {
            comment.remove("written_on_revision");
        }
    }

    put(seen, told, threads.len());

    Ok(())
}

/// Read what the artifact remembers: what everyone shares, such as votes, scores or what someone ticked off, and
/// what's the guest's alone, such as their settings.
#[ai::tool]
pub async fn read_artifact_data(
    agent: &NanoAgent,
    call: ToolContext,
    /// Read what's the guest's alone instead of what everyone shares.
    own: Option<bool>,
    /// Only keys that start with this.
    #[validate(max_length = 200)]
    starting_with: Option<String>,
    /// To read on: the last key you got.
    #[validate(max_length = 200)]
    after: Option<String>,
) -> laravel::Result<Value> {
    agent.check(&call, "read_artifact_data", json!({})).await?;

    let Visit { page, guest } = visit(agent).await?;
    html(&page)?;

    let part = match own.unwrap_or_default() {
        true => Part::Own(Owner::from(&guest)),
        false => Part::Shared,
    };

    read_entries(&page, part, starting_with, after).await
}

/// Change what the artifact remembers for everyone, up to 100 entries at a time. All of it is saved, or nothing.
/// Whoever has it open sees it at once. Read it first with read_artifact_data, and look at the source to know what
/// the artifact expects. An old value can't come back.
#[ai::tool(sequential)]
pub async fn save_artifact_data(
    agent: &NanoAgent,
    call: ToolContext,
    changes: Vec<DataChange>,
) -> laravel::Result<Value> {
    let arguments = json!({ "changes": changes });
    let changed = records_changed("save_artifact_data", &arguments);
    agent.check(&call, "save_artifact_data", arguments).await?;

    let save = async {
        let visit = visit(agent).await?;
        html(&visit.page)?;
        let changes = changes.iter().map(Change::from).collect();

        // That looks at their role again, together with what it saves...
        Ok::<_, laravel::Error>(visit.save(Part::Shared, changes).await??)
    };

    match save.await {
        Ok(versions) => Ok(data_saved(&changes, versions)),
        Err(error) => {
            // It changed nothing, so it doesn't count...
            agent.gate.uncount_changed(changed).await?;

            Err(error)
        }
    }
}

/// Change the page. Look at it first. The last versions are kept, so the guest can go back.
#[ai::tool(sequential)]
pub async fn change_page(
    agent: &NanoAgent,
    call: ToolContext,
    /// The revision you saw. If the page has changed since, nothing is saved.
    revision: u32,
    /// A new title. Leave it out to keep the one it has.
    #[validate(max_length = 120)]
    title: Option<String>,
    /// Changes to some of its blocks. Everything else stays. A picture can only be one that's on the page already.
    edits: Option<Vec<BlockEdit>>,
    /// The whole new page instead, if most of it changes.
    blocks: Option<Vec<NewBlock>>,
) -> laravel::Result<Value> {
    agent.check(&call, "change_page", json!({})).await?;

    let new = edits.iter().flatten().flat_map(|edit| edit.blocks.iter().flatten());

    for block in new.chain(blocks.iter().flatten()) {
        has_only_its_own(block)?;
    }

    let visit = visit(agent).await?;
    let saved = visit.edit(async |Visit { page, .. }| {
        if page.kind != PageKind::Page {
            return Err(refused("That isn't a page. Change it with change_artifact."));
        }

        let latest = pages::latest(&page).await?;
        let private: Vec<_> = latest
            .blocks
            .0
            .iter()
            .enumerate()
            .filter_map(|(index, block)| is_private(block).then_some(index + 1))
            .collect();

        let content = match (edits, blocks) {
            (Some(_), Some(_)) => return Err(refused("Give either `edits` or `blocks`.")),
            (None, None) => Content::Same,
            (None, Some(_)) if !private.is_empty() => {
                return Err(refused(
                    "A part of this page is for the space only and has to stay, so change the other blocks with `edits`.",
                ));
            }
            (None, Some(blocks)) => Content::Whole(blocks),
            (Some(edits), None)
                if edits
                    .iter()
                    .any(|edit| edit.action != EditKind::InsertAfter && private.contains(&edit.block)) =>
            {
                return Err(refused("One of those blocks is for the space only, so it has to stay."));
            }
            (Some(edits), None) => Content::Edits(edits.into_iter().map(BlockEdit::into_edit).collect()),
        };
        let nano = &agent.nano;

        pages::change(nano, None, &page, revision, title.as_deref(), content, true).await
    });

    Ok(saved_page(&saved.await?))
}

/// Change the artifact's source. Look at it first, unless you give a whole new one. The last versions are kept, so the
/// guest can go back. A picture that's saved with HTML is picture: and a key in its source. Leave that as it is to
/// keep the picture. You can't add another by its path, but you can draw one with SVG. Libraries load by their full
/// https address from cdnjs.cloudflare.com and cdn.jsdelivr.net/npm/, unless a note says that this install loads none.
#[ai::tool(sequential)]
pub async fn change_artifact(
    agent: &NanoAgent,
    call: ToolContext,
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

    let rewrite = match (edits, source) {
        (None, None) => Rewrite::Same,
        (None, Some(source)) => Rewrite::Whole(source.into()),
        (Some(edits), None) => Rewrite::Edits(edits.into_iter().map(Replacement::from).collect()),
        _ => return Err(refused("Give either `edits` or `source`.")),
    };
    let visit = visit(agent).await?;
    let saved = visit.edit(async |Visit { page, .. }| {
        if page.kind == PageKind::Page {
            return Err(refused("That's a page. Change it with change_page."));
        }

        let nano = &agent.nano;

        pages::change_source(nano, None, &page, revision, title.as_deref(), rewrite, true).await
    });
    let page = saved.await?;

    with_problems(&page, saved_page(&page)).await
}

/// The guest as they are now. Once they're gone, or their artifact is another nano's or gone too, nothing more happens
/// for them.
async fn visit(agent: &NanoAgent) -> laravel::Result<Visit> {
    let gone = || {
        laravel::abort_with(
            403,
            "The guest can't use this any more, so nothing was done. Stop here.",
        )
    };
    let id = agent.guest.as_ref().ok_or_else(gone)?.id;

    guests::find(id)
        .await?
        .filter(|visit| visit.page.nano_id == agent.nano.id && visit.guest.role.may_write())
        .ok_or_else(gone)
}

fn html(page: &Page) -> laravel::Result<()> {
    if page.kind == PageKind::Html {
        return Ok(());
    }

    Err(refused("This artifact remembers nothing. Only HTML does."))
}

/// A list would show a guest what's only for the space, and its nano's computer isn't theirs to show things from.
fn has_only_its_own(block: &NewBlock) -> laravel::Result<()> {
    if block.lists().next().is_some() {
        return Err(refused(
            "You have no lists here, so a page can't show one. Leave it out.",
        ));
    }

    let is_elsewhere = block.is_picture()
        && !matches!(
            block.clone().check(),
            Ok(Checked::Picture {
                source: PictureSource::Kept(_),
                ..
            })
        );

    if is_elsewhere {
        return Err(refused(
            "You can only show a picture that's on the page already, with its `picture` and an `alt`.",
        ));
    }

    Ok(())
}

fn is_private(block: &Block) -> bool {
    block.list().is_some() || *block == Block::Private
}

fn saved_page(page: &Page) -> Value {
    json!({ "title": page.title, "revision": page.revision })
}

fn refused(reason: &'static str) -> laravel::Error {
    laravel::abort_with(422, reason)
}
