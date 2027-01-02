# Nanocrew

Self-hosted AI teammates, called nanos. Each nano has a job, a memory, a conversation, and a Docker container it runs commands in. Built with Laravel for Rust, Inertia, React, TypeScript and Tailwind.

Read this before any change, and then what fits it:

- The rules of each area you touch, from [the table below](#rules-to-keep).
- [DESIGN.md](DESIGN.md) before you build or change a screen.
- [docs/architecture.md](docs/architecture.md) for how each part works and why its rules are there. Read its section before you change that part.

[docs/README.md](docs/README.md) lists the guides for people who run Nanocrew. Update them in the same change as what they describe, and say each thing in one place.

A change that people who use Nanocrew will notice adds its line to [CHANGELOG.md](CHANGELOG.md) under "Unreleased", in the same pull request. [CONTRIBUTING.md](CONTRIBUTING.md#what-a-good-pull-request-looks-like) says how. If it asks something of whoever updates, that also goes into [docs/updates.md](docs/updates.md).

Every issue you open must use the template from [.github/ISSUE_TEMPLATE](.github/ISSUE_TEMPLATE) that fits, with its labels. `gh` and the API skip templates, so read the file first and follow it.

## How a run works

1. Anything that wants a nano to work calls `actions::runs::enqueue` with a `Person` and a `Trigger`. That saves a row in `runs` and wakes the `Runner`.
2. `services::runner` works through each nano's queued runs, as background work that outlives the request. A nano has a `Lane` for what it does itself and one for each of its subagents. Each does one run at a time, and they don't wait for each other.
3. `actions::runs` picks the run's `ChosenModel`, puts together what the nano works with (`actions::kit`), runs `NanoAgent` and follows its events.
4. A call the owner's rules and mode don't let through pauses, and `actions::approvals` settles it: blocked calls are refused, the checking model answers on Auto, and the rest make the run `waiting` until `approvals::store` queues it again.
5. `actions::begun` saves a step before its tools run, and the framework puts what came of it into the same row. `actions::transcripts` turns those rows into what the page shows. Until a step is saved, it's a `Draft`.
6. `services::feed` tells the owner's open pages that something changed, and they read their props again. Only drafts carry data.

A nano has a conversation of its own, one per group and one per `Subagent`. `Run::conversation` says which one a run is in, and `groups::present` loads the nano for it. `Run::chat` says where people see it. Every run remembers its `chain`: all that one message from the owner, or one run of a routine, set off, also when other nanos do it.

The `runs` table is the source of truth. [A run, step by step](docs/architecture.md#a-run-step-by-step) has the rest.

## How nanos reach other services

Check these before you say that an app is missing, or plan an integration for it:

- **The list of apps** is in `src/services/apps.rs`, and people connect them in Settings, under Apps. Gmail, Google Calendar and Google Drive are on it. Outlook, OneDrive and Dropbox aren't yet: #276 and #277.
- **Any other app** goes through Composio, if whoever runs the install turned it on, or through the address of an MCP server or an API that someone adds. Composio sees all that nanos send to an app and get from it, so never call that way private.
- **Sites and web apps without any of that**, such as local accounting software, work in the nano's browser, with a login from the keychain. They need no integration. A person only steps in for things like a CAPTCHA or a code sent to their phone.

[docs/connections.md](docs/connections.md) and [docs/keychain.md](docs/keychain.md) have the details.

## Rules to keep

Each area has its rules in a file of its own in [docs/rules](docs/rules). A change often touches several, so read all that fit. Each says at its top which files it's for, and Claude Code opens it by itself with those. A new rule goes into the file of its area, and only what holds for almost every change goes here.

| Before you change                                                                  | Read                                                                               |
| ---------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| Spaces, invites, logins, devices, passkeys, single sign-on, a new route            | [Who may do what](docs/rules/access.md)                                            |
| A run, its queue, stopping, what a chat shows and to whom, the feed                | [Runs, and whose work they are](docs/rules/runs.md)                                |
| Routines, webhooks and events from GitHub                                          | [Routines](docs/rules/routines.md)                                                 |
| Any tool, what asks first, cards, questions with options                           | [Approvals, cards and questions](docs/rules/approvals.md)                          |
| Any tool or text that may hold a stranger's words, replies, imports, a nano's file | [Content from outside](docs/rules/outside-content.md)                              |
| Memories, tidying, skills, learning, work history                                  | [Memories, skills and what a nano does by itself](docs/rules/memory-and-skills.md) |
| Nanos that ask, tell or manage each other, subagents, groups                       | [Work between nanos](docs/rules/teamwork.md)                                       |
| Pages, documents, drawings, HTML, guests, links to share them                      | [Artifacts](docs/rules/artifacts.md)                                               |
| Lists, their records, the board                                                    | [Lists and tasks](docs/rules/lists-and-tasks.md)                                   |
| Asking a model, limits on spending, voice, usage reports, errors and traces        | [Models, what they cost and what leaves an install](docs/rules/models.md)          |
| Any request to an address, web pages, search, connected servers and APIs           | [The web, and other services](docs/rules/web-and-connections.md)                   |
| Telegram, Slack, WhatsApp, Teams, Lark, SMS, mail, calls, notices                  | [Chat apps, mail and notices](docs/rules/messaging.md)                             |
| Any tool or route that changes, sends or downloads something                       | [The activity log](docs/rules/activity-log.md)                                     |
| Backups, restoring, saving anything in a new place                                 | [Backups and the server lock](docs/rules/backups.md)                               |
| The sandbox, containers, places, files on a computer                               | [Computers and where they are](docs/rules/computers.md)                            |
| The live screen, the browser, videos, the desktop, the terminal                    | [Screens, the browser and the terminal](docs/rules/screens.md)                     |
| Coding agents, people's own computers, pull requests                               | [Coding, people's own computers and pull requests](docs/rules/coding.md)           |
| Saved logins and payment cards                                                     | [The keychain and payment cards](docs/rules/logins-and-payments.md)                |
| Anything in `resources/`                                                           | [Frontend](docs/rules/frontend.md)                                                 |

These hold everywhere:

- Every handler that takes a `Nano` or `Group` must check `NanoPolicy::manage` or `GroupPolicy::manage`. To delete one, it checks their `delete`, which is only for whoever hired or made it and the space's owners. Those of other spaces are a 404.
- Every route is in the table in `tests/access.rs`, with who may use it.
- A run works for one person, `runs.user_id`, who isn't always the nano's owner. The model, key, connections, rules, mode and timezone come from that `Person`, never from the nano. Only they can answer what the run asks.
- Make a `Person` only from someone signed in, or from something that's theirs, such as a run or a routine.
- Work a nano does always goes through `runs::enqueue` (`enqueue_with_files` for a message with files), never straight to `NanoAgent`, so it survives a restart.
- After saving something a page shows, call `Feed::changed`, or `space_changed` or `person_changed` for what isn't one nano's. Only that space's members, or that person, hear it. Add the prop's name to `LIVE_PROPS` in `resources/js/lib/feed.ts`.
- Declare every new tool in `Declared::of`, and add it to `TOOLS` there. An undeclared one asks in every mode. A tool starts with `agent.check`, because the rules may have changed since its step began.
- Never run a model's command outside `Sandbox`, and never loosen the container's limits without a setting for it.
- What a page has to look up goes through `handlers::lazy`, and what several props need is read once in a `OnceCell` they share. Open pages often ask for one prop again, so nothing may be read before it's known which.
- Never put into an error, a log or a report what someone wrote, nor a key, a token or an address that holds one.
- If you save anything outside the database and the uploads, it has to get into backups: [Backups](docs/rules/backups.md).

## Project Layout

- `src/app.rs` — Application configuration (`Application::configure()`), migrations, auth, routing, and middleware.
- `src/routes/` — Route definitions (`web.rs`, `api.rs`, `channels.rs`).
- `src/http/handlers/` — Request handlers organized by resource.
- `src/http/middleware/` — Application middleware (including `HandleInertiaRequests`).
- `src/models/` — Database models and factories.
- `src/actions/` — Spaces, their members and invites, hiring, archiving and retiring nanos, their memory, groups, work between nanos, connecting servers and signing in to them, making and sharing pages, lists, tasks and the board of them, doing runs, Telegram, Slack, WhatsApp, mail and what they share, notifications, taking in messages and files, importing from other apps, reading chats and transcripts.
- `src/ai/` — The nano agent, its tools, and the model a run uses.
- `src/services/` — The Docker sandbox and the places it can be, the runner, the feed, model providers, MCP servers, APIs, and mail.
- `src/config/` — Application configuration structs.
- `src/console/` — Console commands.
- `database/migrations/` — Database migrations.
- `resources/js/pages/` — Inertia React page components.
- `resources/brand/` — The logo, and the script that makes every icon file from it. Never edit those by hand: change the drawing and run `bun run brand`.
- `link/` — The program for people's own computers, a package of its own. `cargo fmt`, `cargo clippy` and `cargo test` there need `--manifest-path link/Cargo.toml`.
- `telemetry/` — The server that takes usage reports. Its README says where it runs.
- `docs/` — Guides for people who run Nanocrew, `architecture.md` for whoever changes it, and pictures in `images/`. Never edit those by hand: `bun run pictures` takes them from the running app.
- `tests/` — Feature and direct component tests (`#[laravel::test]`).

## Commands

- Run tests: `cargo test` (filter by name, e.g. `cargo test nanos`)
- Run app commands: `laravel <command>` (e.g. `laravel route:list`, `laravel list`, `laravel migrate`), or `cargo run -- <command>` if the `laravel` CLI is not installed
- Try a model as a nano, which costs money: [docs/development.md](docs/development.md#see-how-well-a-model-does). A new behaviour of nanos gets a case in `tests/evals.rs`, with a good and a bad run
- Lint Rust: `cargo clippy --all-targets`
- Format Rust: `cargo fmt`
- Check everything in the frontend: `bun run verify`
- Format frontend: `bun fmt`
- Run the Docker sandbox tests too: `docker build --tag nanocrew-desktop docker/computer`, then `cargo test -- --include-ignored`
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
