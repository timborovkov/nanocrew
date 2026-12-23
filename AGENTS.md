# Nanocrew

Self-hosted AI teammates, called nanos. Each nano has a job, a memory, a conversation, and a Docker container it runs commands in. Built with Laravel for Rust, Inertia, React, TypeScript and Tailwind.

## How a run works

1. Anything that wants a nano to work calls `actions::runs::enqueue` with a `Person` and a `Trigger`. That saves a row in `runs` and wakes the `Runner`.
2. `services::runner` works through each nano's queued runs, one at a time per nano, as background work that outlives the request.
3. `actions::runs` picks the run's `ChosenModel`, runs `NanoAgent` and follows its events. A call the owner's rules and mode don't let through pauses, and `actions::approvals` settles it: blocked calls are refused, the checking model answers on Auto, and the rest make the run `waiting` until `approvals::store` queues it again. A waiting run doesn't hold up the others: `actions::waiting` sets its open step aside while the nano does something else in that chat, and brings it back once it's answered. Between steps, `actions::steering` adds messages the owner sent meanwhile. Their runs become `steered`, and go back to `queued` if the run ends before it says something to the owner. A run gets `MAX_STEPS` steps. On the last one no calls run, so the nano can say how far it got, and the run has `reached_limit`.
4. The framework stores each finished step. `actions::transcripts` turns those rows into what the page shows. Until a step is stored, it's a `Draft`.
5. `services::feed` tells the owner's open pages that something changed, and they read their props again. Only drafts carry data.

A nano has a conversation of its own and one per group (`Seat`). A run with a `group_id` belongs to that group's chat, and `groups::present` loads the nano for it. `actions::delegation` carries requests and answers between nanos, as runs of their own, so nobody waits inside a run. Every run remembers its `chain`: all that one message from the owner, or one run of a routine, set off.

The `runs` table is the source of truth. After a crash or restart, the `recover-runs` tick queues whatever was cut off. The runner and feed live in memory, so only one server process can use a database. `services::server_lock` makes sure of that when `serve` starts, and keeps it out while `restore` runs.

## Rules to keep

- Every handler that takes a `Nano` or `Group` must check `NanoPolicy::manage` or `GroupPolicy::manage`. Other people's are a 404.
- Work a nano does always goes through `runs::enqueue` (`enqueue_with_files` for a message with files), never straight to `NanoAgent`, so it survives a restart.
- A run works for one person, `runs.user_id`, who isn't always the nano's owner. The model, key, connections, rules, mode and timezone come from that `Person`, never from the nano, and only they can answer what the run asks. A `Person` is made from someone signed in, or from something that's theirs, such as a run or a routine. A message never joins a run for someone else, and only its writer's next run reads it if it was held. Work keeps its person through every nano it's handed to: `delegation` saves them with the `Exchange`, and all runs of one `chain` are for them.
- Anything that must not overlap with a nano's work, like deleting it, holds `Runner::reserve` while it happens.
- When the owner says stop, call `runs::stop`, not `Runner::stop`. In a group, call `runs::stop_group`. Both also stop every message that person sent before in that chat, and everything in its chain, wherever that runs. What runs in that chat ends whoever it is for, with its whole chain. Other runs, and what waits for someone else, keep their place.
- Start a routine with `routine_runs::start`, never `runs::enqueue`. It skips a routine that's still busy, also when another nano still works for it. Nobody may be watching what a routine started, so what that asks expires after 30 minutes, whichever nano asks, unless the owner is using that nano's browser just then, and anything else it asks after that is turned down at once. Other questions keep waiting.
- A routine has one `next_run_at`, the first of its `timers`. One run counts for all that are due, so change them through `Timers`, never `next_run_at` alone.
- Something new that can start a routine is a `Cause`, and what it brings goes through `Sent` and marks the run as `outside`. Check its signature over the raw body first, then whether it's for this routine, and only then the limit. What starts nothing goes to `skipped_events`, without what it said.
- An event from GitHub waits in `github_deliveries` while its routine is busy, because it won't come again. Whatever pauses or stops a routine calls `github_deliveries::forget`, as `delegation::stop` does for every chain. What changes which events fit calls `sort_out`.
- Only an owner makes the key for a webhook or GitHub (`routines::make_key`). A nano can turn one on, and never gets to see its address or key.
- What a webhook or GitHub sent is only there while its run lasts. Whatever ends a run calls `routine_runs::forget_webhook`, as `finish` does.
- Save a routine with its `Author`. Text a nano wrote reaches the model as its own note, never as its owner's message.
- Routine runs get a small, separate share of the chat page and of what the model sees, in `actions::transcripts` and `actions::history`.
- A message whose run ended before the nano read it stays in the chat, whether the run was stopped, archived or failed. The nano reads it when the owner writes again.
- End a run with `finish` in `actions::runs`, so messages it never replied to are released.
- What one nano says reaches another through `delegation::quoted`, never as the owner's words. Work for another nano goes by the strictest mode of everyone who asked for it, then and now (`delegation::on_behalf`), so a nano that must ask first can't get around that by asking a trusted one. A routine that such work sets up or changes keeps that in `on_behalf`, for its runs and all they set off, until the owner rewrites the instruction or presses "Looks right". The rules are the owner's, so they count for all nanos alike.
- A connected tool of a server that whoever asked first may not use (`Connected::lent_to`) goes to the owner in every mode, unless they always allow that tool. Everything stricter still wins.
- Work counts as a routine's if one began its chain (`routine_runs::is_behind`), so nanos can't plan for each other without end.
- Helpers can't ask, so they only get tools that `Standing::decide` allows right away.
- A message is never an answer to a card, whatever it says.
- A nano can have several `waiting` runs, and still works on one run at a time. So `waiting` says nothing about whether it's busy, and nothing may expect a single card. They can be in different chats: `waiting::open` has all of them, and `waiting::open_here` those of the chat the nano is loaded for. A card is one run and its `waits_in`, the saved message its calls are in, which stays the same for as long as it waits. Providers reuse the IDs of calls, so always name a card by that message and all the calls it shows, answer it with `runs::answer`, and end one nobody will answer with `waiting::close`. A routine's card expires by queueing its run with a no, and keeps its `waits_in`, so the step still moves and is refused. Read cards from `chats::load`, or `chats::cards` for a nano in a group.
- An answered step moves to the end of the conversation, in the transaction that uses up the answer. So what it returns counts as outside content from there, and a crash either keeps the answer or loses it, but never uses it twice.
- A call without a result makes a provider refuse the whole chat. So `waiting::make_way` settles a step that was cut off before anything comes after it, and `history::complete` repairs what's sent to the model, for chats that are broken already.
- Claude's thinking only goes back while everything before it is exactly what it was, or Anthropic refuses the request. `Thinking::keep_valid` in `ai/thinking.rs` sees to that, at the end of `NanoAgent::prepare_step`. Whatever changes a step's instructions, tools or messages goes before it, and only marks for caching go after.
- An approval counts once, for the exact calls the owner saw. It's cleared before the command runs.
- `Standing::decide` in `services/approvals.rs` is the one place that says whether a call runs, waits or is refused. Declare every new tool in `Declared::of`, and add it to `TOOLS` there. An undeclared one asks in every mode. A tool starts with `agent.check`, because the rules may have changed since its step began. Whatever fails or isn't clear goes to the owner.
- One yes to a page covers its whole site, not only that address, until the next card or the end of the run.
- On Auto, a routine's own instruction tells the checking model what its run is for. The owner's text counts as their words. A nano's counts for less, and only while it's unmarked: written before anything from outside was in sight, or with the owner's yes to exactly that text. The checking model's own yes doesn't clear the mark (`Author`). The owner clears it by rewriting the marked text, or with "Looks right" (`routines::vouch`), which only counts for the text they saw. Whatever a marked one asks for goes to the owner.
- A tool whose results may hold a stranger's words sets `brings_outside`, and a trigger whose message may has it in `Trigger::brings_outside`. After that, anything lasting (`Reach::Lasts`) needs a check, and no rule skips it. A nano's instructions always go to the owner on Ask and Auto. On Never ask, saves run unchecked, but the memory is marked `unchecked` until the owner keeps or edits it. Showing a marked one to a nano brings in outside content too (`Gate::saw_outside`).
- A yes to a click or to typing only counts for what the owner saw (`PageMark`, for the tools in `Declared::uses_page`): the same control, with the same text in the fields. The rest of a page may change by itself, but once another run used the browser (`Declared::MOVE_THE_BROWSER`, which a takeover can too, and with an older image a command) or the owner took control (`waiting::browser_taken`), the address, title and all controls must be the same as well. Controls get new refs when a page loads, so one from before never counts. If that can't be told, it's refused and the nano looks again.
- A reply goes through `actions::replies`, in a nano's own chat only, since a group's messages are rows of its own (`GroupMessage`): `find` checks that the message is in that chat, `framed` gives it to the model as data, and `runs::enqueue_reply` carries its outside mark, also when the original is long out of sight. Only its own words can pick a skill, never what it quotes.
- A skill is lasting text that steers a nano, so it follows the same rules. `skills::usable` is the one place that says which skills a nano can use, and they're those of the person it works for. A nano that saves or changes one with outside content in sight leaves it `unchecked`, unless the owner said yes to that call. Only an owner's edit or "Looks right" (`skills::vouch`) clears an existing mark. An unchecked one marks every run that sees it, even only its name. What a skill says never counts as the owner's words for the checking model. Its files go in `.skills/` on a nano's computer, never among the nano's own.
- Starter skills, in `actions/starter_skills.rs`, are only offered. Never add one for someone. Once added, it's an ordinary skill of theirs. Their steps go by the tools every nano has, and say what to do without the others.
- Nothing from GitHub is saved, and no nano sees any, before its owner has seen all of it. What they add or update to is read again at the exact commit and has to match the `fingerprint` of what was on the page.
- The mark follows a nano's words to other nanos. Take it with `Mark::of` when one says something to another, save it with the words, and `marks::give` it to the run that reads them. It always follows within one chain. Beyond that, a chat hands on everything it can still see: what it read itself, always, and what it only heard, for 30 days (`REPEATS_FOR`) from when the words were first read. Every copy keeps that first time (`outside_at`, and `told_at` for tools), and a repeat never renews it, or two nanos would keep each other marked forever. What helpers say is a tool result, so `split_off` just sets `brings_outside`. For anything else that passes words on, there's `runs::enqueue_carrying`. A routine's run gets the same mark, `outside`, in `routine_runs::queue`: always for a webhook, and otherwise when the routine's name or instruction is marked (`Routine::is_marked`).
- Outside content is worked out from the saved conversation, so a restart can't lose it. It counts for the last 200 messages, twice what the model gets, so it only clears once the content and the replies written while it was in sight are gone. What the messages don't show, a run remembers in `outside`. A nano can still see a routine's run after that, so such a run marks everything it read, and it counts for as long as the nano sees it. So does a run that could see one, and a routine's run that could see outside content in the chat, but that mark (`repeats_outside`) isn't passed on to a routine's next run, or it would never end.
- Known limit: a nano, or a routine in run after run, can repeat outside content each time. Once the original is out of sight, the repeats count as clean. Between nanos they do 30 days after it was first read.
- A step's calls are answered together: a no covers all of them, and calls with an empty or repeated ID never run. Calls that need no check have already run by then.
- A page is data that our components draw (`models::Block`), never HTML. No part of one may hold markup, a style or an address that loads something. A new kind of block needs its limits in `NewBlock::check`.
- Only `page_links::share`, from its owner's own request, makes a page public. Never call it from a tool, and never tell a nano the link. What the public gets is what `page_links::show` puts in its props, so add nothing there that isn't on the page. `guard_shared_pages` covers everything under `/p`, and a visit there has no session.
- Showing a nano a page or a title that's marked `outside` brings in outside content, so its tool calls `Gate::saw_outside`.
- A picture on a page always goes through `pictures::redraw`.
- What counts as a hidden character is written down twice, in `services/hidden.rs` and `resources/js/lib/reveal.ts`. Change both, and add the case to `tests/fixtures/hidden-characters.json`.
- Only `serve` and `restore` hold the server lock. `migrate` and `backup` work beside a running server, so they never take it. A server that starts during a restore fails at once, before it migrates.
- A killed restore leaves the old data or the new, never a mix. Everything is staged first, in volumes with new names, and moving the database into place is the one step that switches over. `docker/start.sh` finishes moving the key, and the next restore clears the leftovers. A starting server only deletes the copies in `.unfinished-…`, never a list of volumes or `.restoring`. A `.restoring` that has a key but no database means the backup is in place and its key isn't, so nothing deletes it. Only moving the database may leave it like that: the folder comes and goes with both in one rename. A computer that's replaced is only deleted once the switch has happened, and never when another database in that folder names it or can't be read. A key that gets replaced is kept beside the new one. Nothing opens the live database for writing before it's known to be whole.
- A backup has the database, uploads, the key and the nanos' workspaces. If you save anything anywhere else, add it to `actions::backups` and to the layout `services::archive` allows. An archive is a stranger's file until it's checked. A restored database only lists computers that belong to this install (`computers`), and whatever it leaves out is named to the owner. `backup` and `restore` never open `Sandbox`, because it reads the live database.
- Everything from Telegram goes through `actions::telegram::inbox`. The transaction that acts on an update also marks it as handled, and `telegram::accounts` alone decides who a sender is. Files are fetched in a tick of their own, so `is_urgent` updates, a stop or an answer to a card, never wait for one. Messages leave through `telegram::replies`, which queues them, never straight through `Api`. Only a whole message counts as one of Telegram's commands. Any other `/name` is a message, so it picks a skill as in the app. An address of Telegram's API holds the bot's token, so it's never logged.
- A forwarded message is a stranger's words: its run is `outside` and `forwarded`, so ask `Run::is_owners_words`, not only for the trigger. It never picks a skill. A file someone sends without forwarding it counts as their own, as in the app.
- A Telegram card shows all of a call, with hidden characters spelled out, or it has no buttons. Pressing one goes through `runs::record_answer`, like an answer in the app. Work goes on while a card waits, so a message that joined a run goes with that run (`Run::joined`), not with whichever ends next.
- A page in Telegram is a link to it in the app (`telegram::page_address`), never the shared one.
- `actions::notices` is the one place that decides who hears about a run, and what the text gives away. A chain is told once, by whoever it began with and when all of it is done (`delegation::goes_on`). A run for another nano tells nothing of its own, except a question. A message from Telegram stays open until then too.
- After saving something a page shows, call `Feed::changed`. Add the prop's name to `LIVE_PROPS` in `resources/js/lib/feed.ts`.
- A provider key never leaves the server. Props get `ConnectionCard`, and errors go through `ChosenModel::explain`, which drops the provider's own words.
- Requests to an address someone typed in must carry `Address::guard` or use the client from `Address::transport`, so they stay where that person may go. An address a server points to goes through `Address::follow` first.
- Tools from connected servers are named `slug__tool`. Never name one of ours with two underscores in a row.
- What a connected server says is outside content: `ai::connections` marks it for the model, and nothing logs it. Its secrets only leave through `sign_ins::credential`.
- A connected tool goes through `Standing::decide` like any other, by its own rule in `mcp_tools`, which belongs to one server's tool at one `fingerprint`. A tool that's new or changed asks in every mode, and so does one set to ask. A block or an ask in `approval_rules` wins over it, and nothing allows one by its name alone. What a server says about a tool, such as that it only reads, changes nothing.
- A run keeps to the connected tools the model was told about when it started (`Gate::tell_about`), and an owner's yes to the version they were asked about (`Reviewed::version`). Their names and descriptions are a stranger's words, so one its owner hasn't looked at as it is now brings in outside content (`unread_tools`). Looking at it ends that, also for chats that already had it. Until then a run that could see such a run gets a copy of its mark, never `outside`, which would stay. So the connection's page must show everything a nano is told about such a tool, with hidden characters spelled out. Answers and errors always count.
- A ChatGPT plan only takes requests shaped as in `ai/chatgpt.rs`, and only through OpenAI's sign-in for open-source apps. Never use the Codex client ID or ChatGPT's own endpoints. Its tokens change on every refresh, so get one with `actions::chatgpt::token` for each request, and hold `changing` when you save an account.
- Ask a model only through `ChosenModel::apply`, which writes down what it took in `usage_records` for the run's person. Prices come later, in the `price-usage` tick, so a run never waits for them. A record keeps its price, and outlives its nano. Use on a ChatGPT plan is never added to what someone spent.
- `Host` in `services::sandbox::docker` is one place a nano's container can be: on this machine, or in a machine of its own at a provider. Everything else about a computer is the same for all, so keep it that way. Looking at a computer must never wake its machine. Whatever makes a start take time says so with `Start::is`, which pages show until the start is dropped.
- `actions::places` decides which place nanos use. The owner's choice wins, and without one the server's environment variables decide. A switch moves nothing: it holds `Runner::reserve` for every nano, and the old computers stay until the owner removes them. `Sandbox::close` keeps every computer from starting meanwhile, also one that nobody reserved, or it could stay on in an account nobody has a key for any more.
- `actions::bringing` copies files from an old computer, only when an owner asks. Meanwhile no place changes and no old computer goes away. The archive is only ever unpacked inside the new container.
- A computer is written down in `computers` before it's made, and crossed out once it's gone. `Sandbox` does both, so removing one always goes through it.
- What counts for the whole install, like where computers run, is behind `InstallPolicy::manage`. Nothing else decides who runs the install.
- The live screen is `http/handlers/screens.rs`, over `services/sandbox/screen.rs`. Only the owner gets it, and only from our own pages (`is_from_here`), since a browser lets any site open a WebSocket. Watching never starts a computer. What a watcher's page sends goes through `ViewOnly`, which lets no key or click by. Control holds `Runner::reserve`, so the nano waits, and wakes the runner after.
- A nano must never be signed in here as its owner. Its browser says `BROWSER_MARK` in everything it asks for, and `refuse_nanos_browser` turns that away before the session, in every web route. A route that anyone may read can leave it out with `without_middleware`. `services::own_sites` only gives the nano a clear answer sooner.
- `request_takeover` always goes to the owner, in every mode (`Reach::HandsOver`), because only they can do it. While that waits, `Standing::decide` refuses whatever would change the page, in every mode, so they never type a password on a page they didn't expect.
- Nothing a nano runs may reach its browser, at any time, or what it leaves there would still be at work when its owner takes control. Commands run as `nano` and the browser as `browser`, nothing runs as root, and sign-ins are in a volume of their own, `{name}-profile`. So whatever we run as `browser` only uses programs and files from the image or from `/home/browser`, opens no port, since any user can connect to one, and puts nothing private on a command line. `docker/computer/pipe.py` and `no_ports.c` see to the ports of Chromium and agent-browser. Only one script at a time uses the browser (`TAKE_TURNS`), and whatever it starts lets go of that lock. The screen takes a number at random, because a nano's own programs take the first ones. When agent-browser is updated, run the tests in `tests/sandbox.rs` again.
- An image without the label `nanocrew.apart` has none of that: commands there can read and move the browser, also while its owner was asked to use it. It keeps its sign-ins in `{name}-browser`, and `screens::show` lets nobody take control there before they were told (`EXPOSED`).
- Known limit: a chat reply from a connected server has no size limit, only the run's 15 minutes.
- Never run a model's command outside `Sandbox`, and never loosen the container's limits without a setting for it.

## Frontend

- Pages get their data as Inertia props and change it with Inertia visits. Don't add a client-side data store or `fetch` calls.
- Use `components/ui/` for controls, `Field` for labelled ones, `Choice` to pick one of a few and `Problem` for what went wrong. Start a missing one from shadcn/ui's Base UI version (`https://ui.shadcn.com/r/styles/base-nova/<name>.json`), with the first line the others have.
- Use the colours and text sizes from `resources/css/tokens.css`, never raw values, so both themes work. Text keeps a contrast of 4.5:1. A new text size also goes in `SIZES` in `lib/utils.ts`.
- What a chat shows is built from a few parts in `components/chat/`: `Message` (one message, its bubbles and its copy button), `ToolLine` (one line for something done), `ChatCard` (something that waits for its owner, or a page that was made), `Speaker` (whose words follow, where more than one nano talks) and `Timeline` (the scrolling part). Anything new in a chat uses them, or says in `data-from` what it is. `chat.css` sets the space and corners from that. `lib/activity.ts` decides which lines show and which calls fold, in a nano's chat and in a group: whatever failed, needs the owner, shows a page or hands work to others never folds. No shadows, and no colour beyond the faces, links, the main button, a status and code.
- Code goes through `CodeText`, which gets the highlighter and the language only when they're needed. A new language is a line in `lib/highlighter.ts`. Code that waits for its owner's OK stays plain.
- Something that opens beside a chat is a panel: add it to `resources/js/panels/index.ts`. A settings page goes in `layouts/SettingsLayout.tsx`. `Settings/Appearance` is a small example.
- React Doctor must report nothing. Never disable a rule, inline or in config. Fix the code.
- Put logic in `lib/` with a `bun test` beside it.
- A refused save goes to its visit's `onError` or its form's `errors`, never to the page's `errors` prop. Saves that happen by themselves use `inBackground` and `inTurn` from `lib/saves.ts`.

## Project Layout

- `src/app.rs` — Application configuration (`Application::configure()`), migrations, auth, routing, and middleware.
- `src/routes/` — Route definitions (`web.rs`, `api.rs`, `channels.rs`).
- `src/http/handlers/` — Request handlers organized by resource.
- `src/http/middleware/` — Application middleware (including `HandleInertiaRequests`).
- `src/models/` — Database models and factories.
- `src/actions/` — Hiring, archiving and retiring nanos, their memory, groups, work between nanos, connecting servers and signing in to them, making and sharing pages, doing runs, Telegram, notifications, taking in messages and files, reading chats and transcripts.
- `src/ai/` — The nano agent, its tools, and the model a run uses.
- `src/services/` — The Docker sandbox and the places it can be, the runner, the feed, model providers, and MCP servers.
- `src/config/` — Application configuration structs.
- `src/console/` — Console commands.
- `src/events/` & `src/listeners/` — Application events and listeners.
- `database/migrations/` — Database migrations.
- `resources/js/pages/` — Inertia React page components.
- `docs/` — Guides for people who run Nanocrew.
- `tests/` — Feature and direct component tests (`#[laravel::test]`).

## Commands

- Run tests: `cargo test` (filter by name, e.g. `cargo test posts`)
- Run app commands: `laravel <command>` (e.g. `laravel route:list`, `laravel list`, `laravel migrate`), or `cargo run -- <command>` if the `laravel` CLI is not installed
- Lint Rust: `cargo clippy --all-targets`
- Format Rust: `cargo fmt`
- Check everything in the frontend: `bun run verify`
- Format frontend: `bun fmt`
- Run the Docker sandbox tests too: `docker build --tag nanocrew-computer docker/computer`, then `cargo test -- --include-ignored`
- Build frontend assets: `bun run build`

## Conventions

- Check the installed framework docs first. Never guess Laravel for Rust APIs from Laravel PHP or other Rust frameworks—use the `writing-laravel-rust-apps` skill to locate and read the exact Markdown docs for the installed `laravel-rust` version.
- Check sibling files before adding new code and match the application's existing patterns. Be disciplined about creating new folders—organize cleanly by domain, keep a model's factory and policy in the same file as the model, and group small sets of events or listeners together rather than splitting every type into its own file.
- Keep handlers lean and resource-oriented, using standard CRUD actions (`index`, `show`, `create`, `store`, `edit`, `update`, `destroy`). When an operation doesn't fit those verbs, create a focused sub-resource handler module rather than adding custom verb functions to an existing resource.
- Write expressive, direct, idiomatic Rust. Favor clear domain names, short cohesive functions, and shallow structure over layers of indirection (no speculative repositories or abstract wrappers). Use comments sparingly—only for a non-obvious _why_, never to narrate what the code does.
- Keep tests straightforward and focused on app behavior. Write HTTP feature tests (`app.get`, `app.post`, etc.) with subsystem fakes (`queue::fake`, `mail::fake`, etc.), and test jobs, listeners, and scheduled logic directly in their own test files. Verify changes with real tests rather than throwaway scripts, and do not test framework behavior itself.

## Skills

Load the relevant skill under `.agents/skills/` when working on these areas:

- `writing-laravel-rust-apps` — Locating version-matched framework docs, application structure, resource handlers, action functions, and Rust style.
- `database-and-models` — Models, typed queries, relationships, forward-only migrations, schema builder, and factories.
- `validation-and-input` — Typed request bodies (`Valid<T>`), query structs (`Query<T>`), authorization hooks, and custom rules.
- `auth-and-authorization` — Session/request authentication, auth pages, `#[policy]` structs, and permission checks.
- `queues-and-workflows` — Queued jobs, durable workflows, events, listeners, and scheduled tasks.
- `ai-sdk` — AI agents, tools, structured output, streaming chat, conversations, embeddings, media generation, classification, and AI fakes.
- `testing-laravel-rust-apps` — Writing feature tests, database/factory/seeder setup, faking subsystems, and testing jobs and scheduled code directly.
- `inertia-frontend` — Building Inertia v3 + React + TypeScript pages, forms, shared props, and Vite assets.
- `upgrading-laravel-rust` — Upgrading `laravel-rust` to the latest release and applying applicable changes from the bundled `docs/upgrade.md`.
