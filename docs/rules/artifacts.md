---
paths:
    - 'src/actions/{artifact_comments,artifact_data,artifact_problems,html_checks,pages,page_links,pictures,drawings,libraries,sheets,sources,opened_files}.rs'
    - 'src/models/{artifact_comment,artifact_entry,artifact_problem,page,block,artifact_setting}.rs'
    - 'src/ai/tools/{artifact_comments,artifact_data,artifacts,pages}.rs'
    - 'src/http/handlers/{page*,artifact_comments,comment_requests,artifact_data,artifact_messages,artifact_problems,artifact_settings}.rs'
    - 'resources/js/components/{artifacts,pages}/**'
    - 'resources/js/lib/{artifact-data,artifact-messages,artifact-problems,artifacts,comments,formulas,frames,marked-text,pages,sheets,use-comments,use-sheet-draft,use-sheet-place,xlsx}.ts'
---

# Artifacts

- What people know as artifacts are `Page`s of several kinds (`PageKind`), which share their versions, links and rules. A page has blocks, and any other kind has a `source`. The kind never changes. Models call HTML code, so `make_artifact` makes that HTML too. What's said about a page here goes for all of them.
- Whoever opens a chat must always get to its artifacts' menu. A drawing that would freeze the browser is refused when a nano makes it (`actions/drawings.rs`). Every other one just shows, without asking first.
- Our own screens never draw a nano's markup. A document goes through `Markdown`, and a drawing is only ever shown as an image (`asImage`), also on a shared page. Nothing serves a source as a file, and nothing a nano wrote runs, except HTML in its frame.
- HTML only runs in `HtmlFrame`, over `/p/frame`, which has an origin of its own and no way out ([why](../architecture.md#html)). Never give either `allow-same-origin`, `allow-popups` or a way to load something from anywhere but `sources::SCRIPTS`, `STYLES` and `FONTS`, never a picture or data, and never take `frame-src` off a page, or a script could send what it knows elsewhere. Whoever runs the install can turn those three off, so ask `libraries::may_load`. What the frame says goes through `readFrame`. It runs once someone opens it, never in a chat. It may share a thread with what they type, so its animations go through the frame's own `requestAnimationFrame`, which holds back the ones that take long. `hold` there does the same for CSS.
- What HTML remembers is in `artifact_entries`, and only `actions::artifact_data` reads or writes it. `Part::Own` only ever gets the `Person` who's signed in, never one a request, a run or a nano names. No tool, prompt, error or log may have anything from it. The frame only asks, with `postMessage`, and gets no address of ours to call.
- A change to the shared part names the version it goes by (`Change::seen`). Never save one without it. The data outlives versions, and an old version can't change it.
- What's in the shared part counts as outside content for a nano, whoever wrote it. A nano only changes the data of its own artifacts.
- What goes wrong in HTML is in `artifact_problems`, and only `actions::artifact_problems` reads or writes it. It's only for the person it happened to, and for the artifact's own nano in a run for them. `transcripts::keep_private` leaves it out for everyone else in the chat. It's a stranger's text, so a nano that gets it calls `Gate::saw_outside`, and it never goes into a message, an error or a log. **Ask to fix** only writes a message, without the title or the errors.
- HTML can only offer a message to its nano (`nanocrew.send`). `OfferBar`, outside the frame, shows it, and only someone's press on Send there posts it. What `readOffer` returns is both what shows and what goes, so change the text nowhere else. One offer shows at a time and nothing replaces it, and Send does nothing for its first moment, or an artifact could swap the words or move the button under a finger.
- What was sent is a run with `Trigger::Artifact`, made only by `runs::enqueue_from_artifact`. It's for whoever pressed Send, but the artifact wrote it. So it's outside content, picks no skill, is never the owner's words for the checking model, and approves nothing.
- Nothing on a public page reports anything, and `/p` has no address for it.
- `html_checks` only uses its own words and the names of known tags, never the source's, because a nano hears of these mistakes without `saw_outside`.
- A picture in HTML comes from the nano's computer. `pages::draw_named` redraws it, and the source keeps its key. The browser gets it as `data:` (`pages::inlined`), all of one artifact within `MAX_SOURCE_PICTURES`.
- A nano can make an artifact of a file on its computer (`Source::is_file`). Nothing says who wrote that, so the version is always marked `outside`, and a rule against `read_file` holds there too. The nano is told nothing of what's in it, except when it's refused, so only that calls `Gate::saw_outside`.
- A file from a chat opens beside it (`actions::opened_files`, `FilePanel`), for whoever may download it, and is a stranger's too. So it's drawn by the same parts as an artifact, and its own address still only serves plain images and downloads. A page of a PDF is such an image (`?page=`), drawn by `services::pdf`. Never serve the PDF itself to be shown.
- A chat doesn't get the sources, only how long they are (`ToolUse::new`). The artifact has them.
- A spreadsheet is data too: JSON that `actions::sheets` checks and our own components draw. Only the browser works out its formulas (`lib/formulas.ts`), with limits on all that could freeze it. A function goes in both `sheets::FUNCTIONS` and `FUNCTIONS` there, and none may ever load or send something. A formula that `parse` can't read goes into an Excel file as text (`lib/xlsx.ts`), and nothing we copy may run where it's pasted.
- A person changes cells with `pages::change_cells`, which names the version they saw and saves all changes as one new version. It takes `PagePolicy::manage`, because the public may be reading it, and keeps the mark for outside content.
- Comments are in `artifact_comments`, and only `actions::artifact_comments` reads or writes them. Everyone in the space may read and write them (`PagePolicy::view`), and nothing under `/p` shows them or that there are any.
- A comment by anyone but the person the run is for counts as outside content, and so do the words it's about if the version or the HTML does. The message that **Send to** writes has nothing of them, only the artifact's number.
- What a frame says is selected is a stranger's word (`readPicked`). It only fills in what someone's own comment is about, where they see it before they send it.
- What's on a page is data that our components draw (`models::Block`), never HTML. No part of one may hold markup, a style or an address that loads something. A new kind of block needs its limits in `NewBlock::check`.
- A page belongs to its nano's space, and everyone there may read and pin it (`PagePolicy::view`). Only whoever hired the nano and the space's owners may share, rename, restore or delete it (`PagePolicy::manage`), because the public may be reading it.
- A page doesn't say who asked for what's on it. So once a space has had a second person, every page a nano looks at counts as outside content.
- Showing a nano a page or a title that's marked `outside` brings in outside content, so its tool calls `Gate::saw_outside`.
- Only `page_links::share`, from a person's own request, makes a page public. Never call it from a tool, and never tell a nano the link.
- What the public gets is what `page_links::show` puts in its props, so add nothing there that isn't on the page, and never what an artifact remembers or what went wrong in it. `guard_shared_pages` covers everything under `/p`, and a visit there has no session.
- A picture on a page always goes through `pictures::redraw`.
