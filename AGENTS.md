# Nanocrew

Self-hosted AI teammates, called nanos. Each nano has a job, a memory, a conversation, and a Docker container it runs commands in. Built with Laravel for Rust, Inertia, React, TypeScript and Tailwind.

Read this before any change. Two more, when they fit:

- [DESIGN.md](DESIGN.md) before you build or change a screen.
- [docs/architecture.md](docs/architecture.md) for how each part below works and why its rules are there. Read its section before you change that part.

[docs/README.md](docs/README.md) lists the guides for people who run Nanocrew. Update them in the same change as what they describe, and say each thing in one place.

A change that people who use Nanocrew will notice adds its line to [CHANGELOG.md](CHANGELOG.md) under "Unreleased", in the same pull request. [CONTRIBUTING.md](CONTRIBUTING.md#what-a-good-pull-request-looks-like) says how. If it asks something of whoever updates, that also goes into [docs/updates.md](docs/updates.md).

## How a run works

1. Anything that wants a nano to work calls `actions::runs::enqueue` with a `Person` and a `Trigger`. That saves a row in `runs` and wakes the `Runner`.
2. `services::runner` works through each nano's queued runs, as background work that outlives the request. A nano has a `Lane` for what it does itself and one for each of its subagents. Each does one run at a time, and they don't wait for each other.
3. `actions::runs` picks the run's `ChosenModel`, runs `NanoAgent` and follows its events.
4. A call the owner's rules and mode don't let through pauses, and `actions::approvals` settles it: blocked calls are refused, the checking model answers on Auto, and the rest make the run `waiting` until `approvals::store` queues it again.
5. `actions::begun` saves a step before its tools run, and the framework puts what came of it into the same row. `actions::transcripts` turns those rows into what the page shows. Until a step is saved, it's a `Draft`.
6. `services::feed` tells the owner's open pages that something changed, and they read their props again. Only drafts carry data.

A nano has a conversation of its own, one per group and one per `Subagent`. `Run::conversation` says which one a run is in, and `groups::present` loads the nano for it. `Run::chat` says where people see it. Every run remembers its `chain`: all that one message from the owner, or one run of a routine, set off, also when other nanos do it.

The `runs` table is the source of truth. [A run, step by step](docs/architecture.md#a-run-step-by-step) has the rest.

## Rules to keep

### Who may do what

- A nano, its memory and a group belong to a space, and everyone in the space may use them. `actions::spaces::role` is the one place that says who is in a space, and every policy asks it.
- Every handler that takes a `Nano` or `Group` must check `NanoPolicy::manage` or `GroupPolicy::manage`. To delete one, it checks their `delete`, which is only for whoever hired or made it and the space's owners. Those of other spaces are a 404.
- Every route is in the table in `tests/access.rs`, with who may use it.
- Only an invite lets someone into a space, through `invites::claim`, in one transaction with the membership.
- An invite's token is in the part of the link after the `#`, and only its hash is saved. Never put it in a path, a prop, a session or a log.
- `members::remove` is the one way out of a space, and ends what the person had running there.
- What costs money or opens an account stays with one person, never the space: connections, keys, sign-ins, saved logins, usage, rules and modes. Routines are one person's too.
- The model in `.env` is only for whoever set the server up, unless `SHARE_SERVER_MODEL` is on. Ask `chosen_model::server_model_for`.
- What counts for the whole install, like where computers run, is behind `InstallPolicy::manage`. Nothing else decides who runs the install.
- Every login is a `Device`. `know_device` writes it down after the handler that logged someone in, whichever way, and ends a session whose device is gone. A login from before there were devices gets one with its next request. The cookie that names a device logs nobody in.
- `devices::end_others` is the one way to log out elsewhere, which changing the password does too. It ends this browser's device too and gives it a new one, or a copy of its cookies would stay logged in. What lets something in from outside later, such as a code for Telegram, is deleted there.
- What was on its way with the old cookies is answered later than the new ones come, so `keep_new_cookies` lets no late answer touch cookies and has the browser ask again.
- Only someone who shows who they are pushes out another device when there are too many (`Came`), never a browser that was remembered.
- Whatever keeps a connection open for someone ends with `devices::until_logged_out`.
- Sessions are never kept in cookies alone (`config::session`), because a late answer would bring one back after logging out.
- A request can go on for long after `know_device` let it in, and its sender may be logged out meanwhile. So whatever lets someone or something in, such as an invite, a shared page, a key, a login for a website, a connection or a code for Telegram, says what nanos may do without asking, answers a card, or steers nanos from then on, takes the request's `devices::Login` and saves in `Login::transaction`, which looks again under the lock that logging out takes. Joining a space, hiring a nano, its profile, memories, skills, routines and which nano answers in Telegram all steer them.
- `watch_body` covers everything else until all of a body is there. The few milliseconds after that are fine for the rest: a message, starting a routine once, lists, pages, and whatever only ends or deletes something. What tells pages about a change waits for the transaction with `db::after_commit`. A handler that waits for another server after that saves in `Login::transaction`. Only what can't be undone and isn't one save, like switching places, calls `Login::ensure` right before it instead. A sign-in somewhere else only ends in the login that began it (`Login::device_id`).
- Whatever changes how someone logs in takes a `Confirmation` and saves in its `transaction`, which checks it and the `Login` once more. That goes by a cookie only the browser that confirmed gets, never by the session alone, because whoever copied its cookies before is in the same one. It counts for one `Purpose`, and downloading a backup is another.
- Never keep in a session what someone may do because they showed who they are.
- Where passkeys work comes from `APP_URL` alone (`Site::here`), never from a request. `passkeys::owner` is the one place that says whose passkey answered.
- What a device sends is a stranger's until `services::passkeys` has checked all of it. Every refusal says the same, so nobody learns who has an account, also when its count went back, which only warns its owner.
- A passkey's challenge is for one reason, one session and five minutes, and `challenges::use_up` lets it count once. It isn't kept in the session, because requests at the same time overwrite each other there.
- The password stays a way in, so nothing may leave someone with only a passkey, which stops working when the address changes.
- Single sign-on goes through `actions::sso`, and `services::oidc` is the one place that checks what a provider says. A login there belongs to an account only through its `SsoAccount`, by issuer and subject, never by email.
- Someone connects a provider while logged in, or with their password on the way to it. Only the first of these replaces what they connected before (`Shown`), or a stolen password would shut its owner out. `connect` checks that the login or password still counts when they come back.
- `sso::join` is the one way single sign-on makes an account, and only with an invite, an allowed domain the provider vouches for, or open sign-up.
- A sign-in at the provider is for one `Purpose` and one session, for ten minutes, and `sso::finish` lets it count once. Its return address comes from `APP_URL` alone. The provider can hold back its answer until someone changes the setting, so whatever saves something from it, also `sso_at`, asks `sso::still` or compares its `mark` in that transaction.
- After the welcome's forms and sign-ins, `welcome::back` chooses between two fixed pages of ours. A sign-in remembers in its own attempt whether it began there. Never send anyone to an address from a request.
- Whether single sign-on is required is read from the database each time (`sso::required`), so `stop-requiring-sso` works beside a running server. While it is, `know_device` ends every login whose `Device::sso_at` is missing or older than `SSO_DAYS`, so a new way to log in needs no check of its own. What notifies someone in a browser asks `devices::that_hear`.
- While single sign-on is required, nothing may change the provider, or nobody could get in. Whoever came with it may have no password (`User::has_password`), so nothing may leave them without the provider, unless whoever runs the install turns it off. `reset-password` on the server is the way back for anyone.

### Whose work it is

- A run works for one person, `runs.user_id`, who isn't always the nano's owner. The model, key, connections, rules, mode and timezone come from that `Person`, never from the nano. Only they can answer what the run asks.
- Make a `Person` only from someone signed in, or from something that's theirs, such as a run or a routine.
- What someone sets for one nano, its mode, its model and what they hear about it, is in `nano_choices` and only counts for them.
- A `Pin` is only for whoever set it. It keeps a nano or a group on top of one person's sidebar.
- A message never joins a run for someone else. If it was held, only its writer's next run reads it.
- Work keeps its person through every nano it's handed to: `delegation` saves them with the `Exchange`, and all runs of one `chain` are for them.
- Only a run's own person is its owner. `actions::people` says who wrote what. Whatever anyone else in the space wrote, in the chat, a memory, a routine or the nano's description, is marked for the model and counts as outside content.
- A file has no such mark. So once a nano's space has had a second person (`Standing::others`), connected tools ask in every mode, unless the tool's own rule is "Always allow".
- Nothing runs for someone who isn't in the space any more: `Gate` checks before every step and tool.
- What a page shows of a chat depends on who looks. What a run asked, why it failed, what its connected tools did, and what its skills say (`ai::skills::without`) are only for its person, also in drafts (`Draft::seen_by`). The model gets the same when it works for someone else (`transcripts::is_public`, `actions::history`).
- What was said in a meeting or on a phone call (`Trigger::is_private`) is only for the run's person. Others, and their models, only get that it's over. Its file never goes to the nano's computer, where everyone can look, and `uploads::seen_by` says who may open it. The nano reads it with `read_transcript` (`actions::heard`).
- What a nano writes itself is for everyone in the space, and the pages for connections and invites say so. So is what it writes to another nano, in a group or as a subagent, which keeps its outside mark.
- Everything else about a run in a group or for another nano is only for its person, as in a nano's own chat: `group_chats::load`, `Teamwork::load` and `subagents::open` take whoever is looking.
- Someone who leaves, or a nano that's set aside, ends its work with `delegation::end_all`, which also closes what it asked others for. Do what it returns (`Aftermath`) once the transaction is saved.

### Runs

- Work a nano does always goes through `runs::enqueue` (`enqueue_with_files` for a message with files), never straight to `NanoAgent`, so it survives a restart.
- Anything that must not overlap with a nano's work, like deleting it, holds `Runner::reserve` while it happens. That's only possible while none of its lanes is at work, and keeps all of them. What only needs the nano itself, like its owner using its browser, holds `Runner::reserve_nano`.
- A run without a `group_id` isn't always in the nano's own chat: a subagent's isn't. So compare `Run::conversation`, or check `subagent_id` too.
- How a subagent's run ends is never sent as the nano's answer.
- End a run with `finish` in `actions::runs`, so messages it never replied to are released.
- When someone says stop, call `runs::stop`, not `Runner::stop`, which only ends the one run it's given. In a group, call `runs::stop_group`.
- Both also stop every message that person sent before in that chat, and everything in its chain, wherever that runs. What the nano itself does in that chat ends whoever it is for, with its whole chain, and so do the subagents that work there for that person. Other people's cards and messages, and runs with other triggers, stay as they are.
- A message whose run ended before the nano read it stays in the chat, whether the run was stopped, archived or failed. The nano reads it when the owner writes again.
- A message someone queued is a `QueuedMessage` and no run, so nothing that looks at work counts it. Only `message_queue::take` turns one into a run, in the transaction that deletes it. The runner calls `message_queue::go_on` before it looks for its next run. What else ends work that a queue waits for calls `advance`.
- Work that's stopped, or didn't end well, pauses the queue of whoever it was for, in the same transaction. Only they can let it go on.
- A call without a result makes a provider refuse the whole chat, so none goes to the model without one. `waiting::make_way` settles a step that was cut off before anything comes after it, and `history::complete` repairs what's sent, for chats that are broken already.
- No tool may run before its step is saved (`begun::save_before_tools`), or a nano would do it again after a crash. The framework only saves a step once its tools are done.
- What a model can read comes from `ChosenModel::limits`, and what a request takes from `ai::room`, never from a fixed number of characters. The latest messages may only be shortened by `Summarizer`, never dropped.
- A run asks a model again only through `actions::tries`, which goes on from what's saved. Give a new failure its `Remedy`, and only `TryAgain` if the same request may well work in a moment. A pause, a limit or a refused request never is. A model that doesn't answer is no error of ours: every such failure is a `RunFailure`, which Sentry doesn't get unless we may have caused it (`RunFailure::is_to_be_expected`).
- A backup model is only ever one that the run's person picked, because its provider reads their work and costs them money. When a run switches, everything that goes by the model switches with it (`With`, `Summarizer::go_on_with`).
- `read_result` only has what the same run was shown before, so it needs no other check. Never save that anywhere.
- `search_chat` and `read_chat` only look in the chat the nano is loaded for, and find what people and nanos wrote, never what tools returned. Each message brings back what was in sight when it was written (`Found::sight`).
- Claude's thinking only goes back while everything before it is exactly what it was, or Anthropic refuses the request. `Thinking::keep_valid` in `ai/thinking.rs` sees to that, at the end of `NanoAgent::prepare_step`. Whatever changes a step's instructions, tools or messages goes before it. Only marks for caching go after.
- After saving something a page shows, call `Feed::changed`, or `space_changed` or `person_changed` for what isn't one nano's. Only that space's members, or that person, hear it. Add the prop's name to `LIVE_PROPS` in `resources/js/lib/feed.ts`.
- Whatever changes who is in a space calls `Feed::moved`, so open pages stop hearing about it.

### Routines

- Start a routine with `routine_runs::start`, never `runs::enqueue`. It skips a routine that's still busy, also when another nano still works for it.
- Nobody may be watching what a routine started. So what that asks expires after 30 minutes, whichever nano asks, unless the owner is using that nano's browser just then. Anything else it asks after that is turned down at once. Other questions keep waiting.
- A routine has one `next_run_at`, the first of its `timers`. One run counts for all that are due, so change them through `Timers`, never `next_run_at` alone.
- Something new that can start a routine is a `Cause`. What it brings goes through `Sent` and marks the run as `outside`. Check its signature over the raw body first, then whether it's for this routine, and only then the limit. What starts nothing goes to `skipped_events`, without what it said.
- An event from GitHub waits in `github_deliveries` while its routine is busy, because it won't come again. Whatever pauses or stops a routine calls `github_deliveries::forget`, as `delegation::stop` does for every chain. What changes which events fit calls `sort_out`.
- What a webhook or GitHub sent is only there while its run lasts. Whatever ends a run calls `routine_runs::forget_webhook`, as `finish` does.
- Only an owner makes the key for a webhook or GitHub (`routines::make_key`). A nano can turn one on, and never gets to see its address or key.
- Save a routine with its `Author`. Text a nano wrote reaches the model as its own note, never as its owner's message.
- A run that nobody asked for (`Run::may_pass`) may say `groups::PASS` when there's nothing to report. `routine_runs::settle_down` makes it `quiet`, which keeps it out of the chat, the list of nanos, notices and what its nano sees. Its run history still has it. Never let that hide a failure, a reached limit or something it made.
- Routine runs get a small, separate share of the chat page and of what the model sees, in `actions::transcripts` and `actions::history`.
- Work counts as a routine's if one began its chain (`routine_runs::is_behind`), so nanos can't plan for each other without end.
- Anyone in the space may pause, stop, delete or take over a routine. Only its own person may start or change it, also through the nano.
- Taking a routine over (`routines::take_over`) closes its webhook and GitHub addresses, forgets what came in through them, and marks its words, also those an event must contain, until the new person has checked them. Only that person sees those addresses and what was skipped, and may open or close them.

### Approvals

- `Standing::decide` in `services/approvals.rs` is the one place that says whether a call runs, waits or is refused.
- Declare every new tool in `Declared::of`, and add it to `TOOLS` there. An undeclared one asks in every mode. A tool starts with `agent.check`, because the rules may have changed since its step began.
- Whatever fails or isn't clear goes to the owner.
- An approval counts once, for the exact calls the owner saw. It's cleared before the command runs.
- Someone can change a text on their card before they say yes, but only what `Declared::editable` names for that tool, never what decides where it goes. `runs::record_edited` checks that and keeps the change with the card, for that one answer (`actions::edited_calls`). It never comes with a rule or a yes to more.
- A changed call runs through `Decision::edit`. The nano's own call stays as it was saved, or providers would refuse it. So the tool asks `Gate::was_edited`, and its result says what it ran with and that the owner changed it. `transcripts::edited` writes that down with the step before it runs, because a step's results are only saved once all of its calls are done.
- A step's calls are answered together: a no covers all of them, and calls with an empty or repeated ID never run. Calls that need no check have already run by then.
- One yes to a page covers its whole site, not only that address, until the next card or the end of the run.
- Subagents can't ask, so they only get tools that `Standing::decide` allows right away. What they and their nano are told about that comes from the same list (`NanoAgent::subagent_tools`).
- New accounts start on Auto (`spaces::create_account`). The model that checks is the one its person picked for that, or the one the nano works with (`ChosenModel::for_approvals`), so no other provider reads anything unless someone chose it. The backup only checks when that one doesn't answer, never for a second opinion on an unclear answer.
- On Auto, a routine's own instruction tells the checking model what its run is for. The owner's text counts as their words. A nano's counts for less, and only while it's unmarked: written before anything from outside was in sight, or with the owner's yes to exactly that text.
- The checking model's own yes doesn't clear the mark (`Author`). Only the owner clears it, by rewriting the marked text, or with "Looks right" (`routines::vouch`), which only counts for the text they saw. Whatever a marked one asks for goes to the owner.
- A yes to a click or to typing only counts for what the owner saw (`PageMark`, for the tools in `Declared::uses_page`): the same control, with the same text in the fields. The rest of a page may change by itself.
- Once another run used the browser (`Declared::MOVE_THE_BROWSER`, which a takeover can too, and with an older image a command) or the owner took control (`waiting::browser_taken`), the address, title and all controls must be the same as well. If that can't be told, it's refused and the nano looks again. Controls get new refs when a page loads, so one from before never counts.
- `request_takeover` always goes to the owner, in every mode (`Reach::HandsOver`), because only they can do it. While that waits, `Standing::decide` refuses whatever would change the page, in every mode, so they never type a password on a page they didn't expect.

### Cards that wait

- A message is never an answer to a card, whatever it says.
- A nano can have several `waiting` runs, and still works on one run at a time. So `waiting` says nothing about whether it's busy, and nothing may expect a single card. They can be in different chats: `waiting::open` has all of them, and `waiting::open_here` those of the chat the nano is loaded for.
- A card is one run and its `waits_in`, the saved message its calls are in, which stays the same for as long as it waits. Providers reuse the IDs of calls, so always name a card by that message and all the calls it shows. Answer it with `runs::answer`, and end one nobody will answer with `waiting::close`.
- A routine's card expires by queueing its run with a no, and keeps its `waits_in`, so the step still moves and is refused.
- Read cards from `chats::load`, or `chats::cards` for a nano in a group. `approval_queue::load` has those of one person from all chats, for the page with everything that waits (`/approvals`). It only gathers what's theirs to answer, and nothing there answers several at once.
- Tell someone about a card with `messaging::approval_path` or `approval_address`, never the chat's address. While that page is open in front of them, nothing else tells them.
- An answered step moves to the end of the conversation, in the transaction that uses up the answer. So what it returns counts as outside content from there, and a crash either keeps the answer or loses it, but never uses it twice.
- Work goes on while a card waits, so what a nano did for others can come in the middle of someone's paused run. `history::start_of` begins after the last of that, because the run's own part is sent as it was saved. Someone else's card only says who it waits for (`Card::person`).

### Questions with options

- A `Question` (`actions::questions`) ends the nano's turn, and nothing waits for it. It isn't a card, and no answer to one, clicked or typed, is ever a yes to a call.
- A click is a message from whoever was asked, but a nano wrote its words. So they're in `picked`, on the `Run` and the `GroupMessage`, and never in a `prompt` or `text`. That way they pick no skill, name no nano, and aren't the owner's words (`Run::is_owners_words`). Whatever shows what someone said has to look at `picked` too, and tells a model that it was clicked (`questions::clicked`).
- The question keeps the nano's outside mark, and the click gives it to its run. Whatever finds a click again later goes by that mark too, such as `chat_search`.
- For the checking model, what the person typed for the work that led to the question goes on counting. An option they clicked is told apart from that, weighs less, and is left out once the question is marked.
- What a click sets off stays held to whatever held the work that asked: the modes of other nanos it was for, and at least Auto if a mail led to it (`Run::on_behalf`). So such a click never joins other work.
- A click counts once: `questions::answer` closes the question in the transaction that makes the run. Only the person who was asked can click, and for anyone else the question is a 404.
- Whatever they write in that chat after it was asked passes the question over (`questions::pass_over`), from wherever it comes. A queued message counts by when it was written.
- One question for each run, and a newer one from the same nano in the same chat takes the place of the older. One whose step was cut off before it was saved has no card, so `questions::drop_unseen` deletes it.
- Subagents, runs that look back (`Trigger::looks_back`) and work for other nanos (`Run::exchange_id`) don't get `ask_question`. A nano that keeps at something only has `ask_owner`, because its goal has to wait. With options, that makes a `Question` too.
- A routine's question stays open for as long as it takes. It never expires, keeps the run from being `quiet`, and is told in `actions::notices`.
- People hear about a question once (`Question::told`), with its options, when the work it belongs to is done. `questions::to_tell` looks at the whole chain, because another run may end that. What ends later in the same chain, such as a command, has news of its own.
- In a group, what someone types without a name goes to the nano whose question is open (`groups::asking`), also when its last message has no question in it.
- Outside the app a question is text (`questions::in_words`), without buttons.

### Content from outside

- A tool whose results may hold a stranger's words sets `brings_outside`, and a trigger whose message may has it in `Trigger::brings_outside`. Ask `Declared::showed_outside` about a result: only an empty folder holds nobody's words. After that, anything lasting (`Reach::Lasts`) needs a check, and no rule skips it. Only what a nano writes to its memory (`Reach::Remembers`) goes ahead. No nano can change its own instructions. Those of another count as managing (`Reach::Manages`), see below.
- A nano saves and corrects memories without asking, in every mode, unless its owner set a rule. One it wrote with outside content in sight is marked `unchecked` until the owner keeps or edits it, unless they said yes to exactly that call. Forgetting one leaves nothing to mark, so that's `Reach::Lasts`. On Never ask, all of that runs unchecked. Showing a marked one to a nano brings in outside content too (`Gate::saw_outside`).
- The mark follows a nano's words to other nanos. Take it with `Mark::of` when one says something to another, save it with the words, and `marks::give` it to the run that reads them. For anything else that passes words on, there's `runs::enqueue_carrying`.
- The mark always follows within one chain. Beyond that, a chat hands on everything it can still see: what it read itself, always, and what it only heard, for 30 days (`REPEATS_FOR`) from when the words were first read. Every copy keeps that first time (`outside_at`, and `told_at` for tools), and a repeat never renews it, or two nanos would keep each other marked forever.
- A subagent gets the mark with its task, and gives its own back with its result.
- A routine's run gets the same mark, `outside`, in `routine_runs::queue`: always for a webhook, and otherwise when the routine's name or instruction is marked (`Routine::is_marked`).
- Outside content is worked out from the saved conversation, so a restart can't lose it. It counts for the last 200 messages, twice what the model gets, so it only clears once the content and the replies written while it was in sight are gone. What the messages don't show, a run remembers in `outside`.
- A nano can still see a routine's run after that. So such a run marks everything it read, and it counts for as long as the nano sees it. So does a run that could see one, and a routine's run that could see outside content in the chat. But that mark (`repeats_outside`) isn't passed on to a routine's next run, or it would never end.
- Known limit: a nano, or a routine in run after run, can repeat outside content each time. Once the original is out of sight, the repeats count as clean. Between nanos they do 30 days after it was first read.
- What counts as a hidden character is written down twice, in `services/hidden.rs` and `resources/js/lib/reveal.ts`. Change both, and add the case to `tests/fixtures/hidden-characters.json`.
- A message can answer several earlier ones, or parts of them (`models::Reply`), each with its own words, in a nano's chat and in a group. All of that goes through `actions::replies`. `read` checks that each message is in that chat and holds the words that were picked as one piece (`Original::holds`), so nobody quotes what wasn't said. For a nano's message that goes by what the page shows of its Markdown (`services::shown`). `holds` in `lib/replies.ts` and `lib/shown.ts` do the same, and both sides are tested with `tests/fixtures/picked-words.json`. Whatever else the page puts between a nano's words can't be selected (`select-none`), or a quote across it would be refused.
- Only what someone typed goes in a run's `prompt`, a `GroupMessage`'s `text` or a `Goal`'s, so only that can pick a skill or counts as the owner's words. `framed` gives what it answers to the model as data. The outside mark comes along, also when the original is long out of sight: `runs::enqueue_reply` carries it in a nano's chat, `groups::hear` in a group, and `goals::hear` for as long as a nano keeps at something.
- A message in a group that names nobody goes to the nanos it answers. `goesTo` in `lib/groups.ts` says the same before it's sent.
- An import from another app (`actions::imports`) is a stranger's file. `services::imports` reads it without following any of it, and takes out hidden characters first and then what looks like a key, so a new field goes through `Cleaner::clean` as well. Say what kind of thing was left out and where, never what it was.
- Memory, skills and routines from an import stay marked until their owner checked them (`Author::Import`). Every routine starts paused, and nothing in one starts a run, connects anything, or changes a mode or rule. What's said about when a routine runs is never dropped: what can't be a schedule here goes to its list of what's left to do.
- Only the instructions in an import count as the owner's, so a bot whose instructions the page cut short can only come over once they were opened in full (`NewBot::is_cut_short`, which counts like `startOf` in `lib/imports.ts`).
- Nothing of an import is kept before someone chose from it. The page sends the files again, and the `fingerprint` has to match what it showed. Each bot is one transaction, and its conversation gets its ID from the import's key, so trying again never makes a nano twice.
- Only one import is read at a time, and its files are loaded once it's their turn, or those of everyone who waits would fill the memory. Only one is made at a time too (`imports::hold`), or two could make the same nanos.
- A nano's file (`services::imports::nano_file`) is an import like the others, and counts for no more because Nanocrew made it. It's put together from the fields of `NanoFile` alone, never from a model with some taken out. Think of a stranger who reads it before you add one, and write it down in `docs/nano-files.md`. An older Nanocrew names a field it doesn't know, so `VERSION` only goes up when it would read a file wrong.
- `NanoPolicy::give_away` says who may save one, by the same rule as for sharing a page. `actions::nano_files` only offers what's that person's own: their skills, routines and memories, and none that's still marked. The page shows all of it, and `seen` has to match when the file is made.
- Nobody but a person gets such a file, as a download. Never add a tool, a link or an upload for one.
- A .zip is only read with `services::zip`, and a .tar.gz from someone's computer with `services::tarball`, in memory, and every read has a limit.
- The folders of other apps hold keys. `services::imports::homes` opens only an agent's own instructions, notes, skills and routines, never a file with settings or sign-ins, and `lib/folders.ts` sends no others. A new file goes into both, and into `tests/fixtures/import-homes.json`, which both are tested with.
- One archive can hold very many agents and paths, so what `homes` looks for goes through `Paths::under` and is found once for all agents, never by going through every path for each.

### Tidying memories

- `actions::tidying` is the only thing that changes memories by itself, without a run or a person. One tidying is for one person and one nano, with that person's model, and only once they turned it on (`users.nanos_tidy_since`).
- It only sees and changes what that nano wrote for that person. What a person wrote goes along to be read, and never changes. Neither does what came back from an earlier tidying, or what a person typed while the nano already had it (`Memory::settled`). What the nano wrote for others and shared memory don't go to the model at all.
- It gets no chat, so nothing private can reach the space through it. Never give it one.
- What nobody checked is tidied apart from the rest (`Pile`), and stays `unchecked`. So a stranger's words never steer what happens to the others, and tidying never clears a mark.
- What the model answers is only a wish. `apply` checks each change against `Limits` and against what the memories say by then, drops nothing once anything it read has changed, and saves all of it with the journal at once.
- A tidying is saved before the model is asked, so one that failed or was cut off waits for the next night. It's no run: it holds no lane, shows in no chat and tells nobody.
- `tidying::restore` never loses what changed since: that stays beside what comes back. After seven days `forget_old` deletes what the memories said before.

### Skills

- A skill is lasting text that steers a nano, so it follows the same rules. `skills::usable` is the one place that says which skills a nano can use, and they're those of the person it works for.
- A nano that saves or changes one with outside content in sight leaves it `unchecked`, unless the owner said yes to that call. Only an owner's edit or "Looks right" (`skills::vouch`) clears an existing mark. An unchecked one marks every run that sees it, even only its name.
- What a skill says never counts as the owner's words for the checking model.
- A nano looks back at a quiet chat with `Trigger::Learning` (`actions::learning`). Nobody asked for that, so it only has the tools for its memory, its skills and the chat, never shares anything new (`NanoAgent::keeps_to_itself`), and notifies nobody. Its card in the chat is all that says it needs an answer.
- It never keeps anyone waiting: `quiet_chats::make_way` ends it once anything else is queued, unless its owner has answered it, and no message or queue counts it as work. Whatever it saves shows in the chat. If it saved nothing, or failed, all of it is `quiet`.
- A skill's files go in `.skills/` on a nano's computer, never among the nano's own.
- Starter skills, in `actions/starter_skills.rs`, are only offered. Never add one for someone. Once added, it's an ordinary skill of theirs. Their steps go by the tools every nano has, and say what to do without the others.
- Nothing from GitHub is saved, and no nano sees any, before its owner has seen all of it. What they add or update to is read again at the exact commit and has to match the `fingerprint` of what was on the page.

### Work history

- Where nanos report what they worked on is a `WorkHistory`, one person's, like the connection it goes through. It's off until they connect a service. A new service is a `HistoryService`, never a second way to report.
- `work_history::for_nano` is the one place that says whether a nano reports for someone. Which nanos may use the connection decides that too, and `for_run` leaves out work that a nano without it asked for.
- A nano reports only through `report_work`, which goes to that one place without asking (`Reach::Reports`), so it takes nothing else. Never let it hear what the service said, not even an error, or every chat would have outside content in sight. Reading there goes through the service's own tools, like any connected ones.
- What looks like a key is taken out before a report leaves (`work_history::report`).
- `actions::quiet_chats` starts what a nano does by itself once a chat is quiet (`Trigger::LOOKS_BACK`): first the report, then the learning. Ask `Trigger::looks_back` for what holds for both. A report's run only has `report_work` and what reads the chat.

### Work between nanos

- `actions::delegation` carries requests and answers between nanos, as runs of their own. Nobody waits inside a run.
- What one nano says reaches another through `delegation::quoted`, never as the owner's words.
- Work for another nano goes by the strictest mode of everyone who asked for it, then and now (`delegation::on_behalf`), so a nano that must ask first can't get around that by asking a trusted one. The rules are the owner's, so they count for all nanos alike.
- A routine that such work sets up or changes keeps that in `on_behalf`, for its runs and all they set off, until the owner rewrites the instruction or presses "Looks right".
- A connected tool of a server that whoever asked first may not use (`Connected::lent_to`) goes to the owner in every mode, unless they always allow that tool. Everything stricter still wins.
- Nanos never see each other's computers. `actions::shared_files` copies files when a nano gives them, and `Delivery` puts them in a new folder on the other computer, in every place alike and never over a file. They count as outside content.
- What comes with a request or an answer is an `Upload` of the run that reads it (with a `folder`). What a group has, or an answer still waits for, is a `SharedFile`. Their `path` is empty once a file is no longer kept, so check that before you use it. Rows only move from `shared_files` to `uploads`, which is why the sweep looks there first.
- Copying takes a while, so check everything again in the transaction that saves the files: Stop, whoever gets them, the limits and the room.
- What a nano gives a group is limited for each request, over all runs of its `chain` (`shared_files::given_for`), and `groups::missed` counts it once, so nobody can push out what others said.

- `tell_nano` is an exchange without `awaits_answer`. Nothing comes back, and what the other nano does is work of its own, so nothing waits for it. All other limits and rules are those of a request.
- A nano that names another one with an `@` in its reply to a group gives it a turn there (`Trigger::Mention`, from `groups::reply`). That's an exchange nobody waits for, so the mode, the mark and Stop follow it like any request. It's never the owner's words, and may be passed. Nothing else a nano says in a group wakes anyone.
- `MAX_MENTIONS` holds for all those turns of a chain together, because every one costs something and two nanos wouldn't stop by themselves.
- `MAX_ASKS`, `MAX_DEPTH` and `MAX_MADE` hold for a whole chain, or nanos could keep each other going for good. Whoever runs into one calls `delegation::reached_limit`, and the person reads it in the chat where the work began.

### Nanos that manage others

- `actions::managing` is the only way a nano touches another one. It looks at everything twice: when it's asked about, and in the transaction that saves it. A new kind of change goes through `prepare`, so both see it.
- Never let a nano change these: when nanos ask, rules, connections and keys, who may use a nano, `manages`, or itself. Deleting for good is only for people too.
- Such a call (`Reach::Manages`) goes by the mode, and to the owner in every mode once outside content is in sight. No "Always allow" covers it. A yes is for the exact `NanoChange` on the card.
- A new nano gets its maker's mode if the account's is looser. New words for a nano that asks less often than its writer go to the owner on Auto too.
- What a nano wrote about another is never a person's words. `written_by_nano` keeps that, for the prompt and the checking model, until someone presses "Looks right" for the text they saw (`nanos::vouch`).

### Subagents

- They never start subagents, ask other nanos, save anything lasting or use the browser. One that uses the desktop gets [a screen of its own](#the-desktop).
- A subagent's result is saved in the transaction that ends its run. That also queues a `Trigger::Report` run, unless one waits already for the same person, chat and chain.
- A report's run takes every result that's ready when it starts (`subagents::take`), and gives them back if it's cut off before it said anything. So a crash neither loses nor repeats one, and several that end together cost one turn. One that ends right after that still counts as to come (`subagents::to_come`), because the next report brings it.
- Neither `Trigger::Subagent` nor `Trigger::Report` is the owner's words. `subagents::told` quotes results as data.
- All work of subagents and all reports of one `chain` draw from the same `MAX_PER_REQUEST`, or two could keep each other going for good. How many of a nano's work at once is `SUBAGENTS_AT_ONCE`.
- A nano only finds a subagent through `subagents::find`, which looks in the chat it was started in and for the same person.
- Everyone in the space may read a subagent's task and result, and only its person its steps (`subagents::open`, and `PERSONAL_TOOLS` for what the nano looked at). What it writes meanwhile is a step too (`Draft::is_subagents`).
- A request isn't done while its subagents work. Whatever asks whether something is still busy, such as a routine or another nano that waits for an answer, looks at the whole chain (`delegation::goes_on`).
- A report may be answered with `groups::PASS` (`Run::may_pass`), and so may a run of a routine. No page, message or list of chats shows that. Anything new that shows what a nano said must leave it out too. Only what broke off may be the beginning of one (`groups::may_be_a_pass`), since "NO" can be a whole answer.
- If the last subagent is stopped after such a pass, nothing else would bring the nano back, so it gets one more turn (`subagents::go_on`).
- Whoever may delete or archive a nano, or take it out of a group, can do that while its subagents work for others, whom they can't stop in the chat. `subagents::make_way` ends those first, once nothing else can refuse it, and `subagents::hold` also keeps the nano then.
- Their steps go 30 days after their last work (`subagents::forget_old_steps`). The task and the result stay.

### Artifacts

- What people know as artifacts are `Page`s of several kinds (`PageKind`), which share their versions, links and rules. A page has blocks, and any other kind has a `source`. The kind never changes. Models call HTML code, so `make_artifact` makes that HTML too. What's said about a page here goes for all of them.
- Whoever opens a chat must always get to its artifacts' menu. A drawing that would freeze the browser is refused when a nano makes it (`actions/drawings.rs`). Every other one just shows, without asking first.
- Our own screens never draw a nano's markup. A document goes through `Markdown`, and a drawing is only ever shown as an image (`asImage`), also on a shared page. Nothing serves a source as a file, and nothing a nano wrote runs, except HTML in its frame.
- HTML only runs in `HtmlFrame`, over `/p/frame`, which has an origin of its own and no way out ([why](docs/architecture.md#html)). Never give either `allow-same-origin`, `allow-popups` or a way to load something from anywhere but `sources::SCRIPTS`, `STYLES` and `FONTS`, never a picture or data, and never take `frame-src` off a page, or a script could send what it knows elsewhere. Whoever runs the install can turn those three off, so ask `libraries::may_load`. What the frame says goes through `readFrame`. It runs once someone opens it, never in a chat.
- A picture in HTML comes from the nano's computer. `pages::draw_named` redraws it, and the source keeps its key. The browser gets it as `data:` (`pages::inlined`), all of one artifact within `MAX_SOURCE_PICTURES`.
- A nano can make an artifact of a file on its computer (`Source::is_file`). Nothing says who wrote that, so the version is always marked `outside`, and a rule against `read_file` holds there too. The nano is told nothing of what's in it, except when it's refused, so only that calls `Gate::saw_outside`.
- A file from a chat opens beside it (`actions::opened_files`, `FilePanel`), for whoever may download it, and is a stranger's too. So it's drawn by the same parts as an artifact, and its own address still only serves plain images and downloads.
- A chat doesn't get the sources, only how long they are (`ToolUse::new`). The artifact has them.
- What's on a page is data that our components draw (`models::Block`), never HTML. No part of one may hold markup, a style or an address that loads something. A new kind of block needs its limits in `NewBlock::check`.
- A page belongs to its nano's space, and everyone there may read and pin it (`PagePolicy::view`). Only whoever hired the nano and the space's owners may share, rename, restore or delete it (`PagePolicy::manage`), because the public may be reading it.
- A page doesn't say who asked for what's on it. So once a space has had a second person, every page a nano looks at counts as outside content.
- Showing a nano a page or a title that's marked `outside` brings in outside content, so its tool calls `Gate::saw_outside`.
- Only `page_links::share`, from a person's own request, makes a page public. Never call it from a tool, and never tell a nano the link.
- What the public gets is what `page_links::show` puts in its props, so add nothing there that isn't on the page. `guard_shared_pages` covers everything under `/p`, and a visit there has no session.
- A picture on a page always goes through `pictures::redraw`.

### Lists

- A list (`models::List`, with `Record`s) belongs to a space, like pages do, and everyone there works with it. All reads and changes go through `actions::lists`, which checks each value (`Field::read`), the limits, and that whoever changes or deletes a record saw its latest `version`.
- Whatever is deleted from a list can come back for 30 days, all at once by the key it was deleted with (`Record::deleted_in`, one for each run or click). Nothing pushes it out sooner: a delete it leaves no room for is refused.
- An old value can't come back. So a request asks once it has changed or deleted more than 50 records that were there (`approvals::CHANGED_FREELY`). `Gate::check` counts that on the run, before anything happens, for all the nanos of the request together.
- `Answer::ForRequest` covers the rest of the same run for that tool and that list (`Run::yes_to_lists`). It ends once the run takes in another message (`list_changes::covered`) or its owner says no. One given without anything from outside in sight ends when there is. With it in sight, only deleting can be covered (`Standing::yes_can_cover`), never a change to a record.
- What a call would do to a list is put into words in one place, `list_changes::of`, for the card in the app, in Telegram and for the checking model. It marks what others wrote, and whoever shows it reveals hidden characters. It refuses a call that can't work before anyone is asked.
- The checking model gets every record too, or the owner looks: the nano chooses the order, so nothing may be left out at the end.
- What was shown is what a yes is for: the call only runs while the list's fields are still called the same (`Gate::fields_shown`), and records have a version for that.
- A page that shows a list only holds which one, which of its fields and what people may do there (`models::list_block`), by the ids of fields, which never get reused.
- What a browser sends is checked by `page_lists::allowed` against the page's newest version, never against what the browser says it shows. `page_lists::views` sends nothing the page doesn't name.
- Nothing on a page saves by itself: it takes someone's click or key. The fields and what people may do there guide them, and keep nothing from them: everyone in the space can open the list itself.
- What changes a list announces it (`lists::announce`), and an open page then reads only the blocks that list is in. A block names every list it reads in `reads`, the linked ones too.
- Nothing of a list is ever public. `page_links::open` puts `Block::Private` in place of every block that shows one, so a new kind of block that does needs its arm in `Block::list`.
- What a record says is its writer's own only if that person typed it, or a nano wrote it for them with nothing from outside in sight (`is_from_others`). Everything else counts as outside content for good: what someone else wrote or changed, and every imported file.
- A tool that shows any of that calls `Gate::saw_outside`, right after it found the list, because an error can say others' words too. Changing or deleting someone else's record counts as that as well, before the decision. That mark is why changing a list is `Reach::Keeps`: it asks only once something from outside is in sight or once it's many records, and a rule can allow it.
- Text on its way to a CSV file is a `csv::Cell::Text`, which no spreadsheet runs.

### Tasks

- A task (`models::Task`) belongs to a space, and everyone there works from the same board. All changes go through `actions::tasks`, which checks the limits and that whoever changes or deletes one saw its latest `version`, writes a line in its history and announces it. `actions::boards` reads what the page shows.
- Undoing a move (`tasks::take_back`) needs no version. It names the move, and only works while that's the task's last one. Moved back to a finished column, a task gets back whoever did it, also if they're gone.
- Text saved from the page never replaces one its writer hadn't seen when they pressed Save (`write` in `lib/use-task-saves.ts`). Moves go by what's on screen once it's their turn.
- Moving a task or naming who does it never starts anything, also when a nano does it.
- Nanos work on the board with the tools in `ai/tools/tasks.rs`. They never delete a task. Their changes are `Reach::Keeps`, like those of lists, and replacing a description counts towards `approvals::CHANGED_FREELY`, because the old one is gone.
- A tool that shows what a task says, or changes one, looks at every `Byline` of it and calls `Gate::saw_outside`, for a change before it's decided. A change names the task by its number and its title, since that's what its owner reads on the card.
- When someone leaves or a nano is deleted, their open tasks become free, and finished ones keep who did them.
- Each text of a task keeps a `Byline`: who wrote it, for whom, and whether others had a hand in it. Text that someone changed stays marked as from others, because part of it may still be theirs. Whatever gives a nano this text has to look at that (`Byline::is_from_others`).

### Models and what they cost

- A provider key never leaves the server. Props get `ConnectionCard`, and errors go through `ChosenModel::explain`, which drops the provider's own words.
- Ask a model only through `ChosenModel::apply`, which writes down what it took in `usage_records` for the run's person. A run never waits for prices, which come later, in the `price-usage` tick. A record keeps its price, and outlives its nano. Use on a ChatGPT plan is never added to what someone spent.
- A model for one kind of work (`Specialty`, in `special_models`) is only ever one that the run's person picked. `ChosenModel::for_run` is the one place that decides what a run begins with, by the kind of its subagent. Only its person sees its name (`Shown::of`). A task never changes the model in the middle of a chat, because the new one would have to read all of it again.
- How much a model thinks is its person's choice (`Effort`), and only `ChosenModel::apply` tells it. Checks and summaries take low effort. A model only gets a level that the public list names for it, because others refuse the whole request, and Claude's thinking is never turned on or off with it.
- What a provider needs to keep the start of a chat is up to `ai::caching`, by the provider of the model that's asked. Only providers whose documentation says so get a key for each conversation (`fields_for`), because others may refuse the whole request for it. It's a hash for one conversation and one person. Never log it or put anything readable in it.
- What goes to a model starts the same in each step and run, unless something about it changed. So anything that changes by itself, such as a time or what a nano remembers, goes with the latest message, and lists have a fixed order.
- Trying out a model (`welcome::test_model`) is for no nano, and goes through `ChosenModel::apply` like any other request.
- What someone may spend, and whether they paused their nanos, is checked by `spending::before_asking` right before every request to a model: in `Meter::middleware`, `voice::hear`, `readings::read` and `making_pictures::make`. A new way to ask one calls it too. Both are one person's, and only hold back work for them.
- A limit only holds back a provider that costs money (`prices::is_paid`), and a pause holds back everything. What starts by itself asks `spending::hold_on` first, as `routine_runs::queue` and `goals::go_on_due` do, so it doesn't fail each time.
- `spending::pause` ends all of someone's work, and pauses what their nanos keep at (`goals::stop_all`), in the transaction that saves the pause. After that it has them leave their meetings. Setting a limit or letting nanos go on saves in `Login::transaction`.
- What someone says goes only where they were told, and only through `voice::hear` in `actions/voice.rs`. If the model they picked is gone, never use another one. Sound is never kept or logged, and a provider's own words about it aren't shown.
- What a nano wrote is only read aloud through `actions/readings.rs`, by the same rules. The browser sends a message's key and never its text. In the interface, everything that's heard goes through `lib/aloud.ts`, so only one thing is at a time, and nothing while the microphone listens.
- Pictures are only made through `actions::making_pictures`, with the model the run's person picked for that, and never with another one. Each is counted before it's asked for (`paid_pictures`), for all of a `chain` together, and asked for once: one that failed may have been charged. A model whose price nobody tells can't be picked (`image_models::has_price`), except on someone's own server.
- A ChatGPT plan only takes requests shaped as in `ai/chatgpt.rs`, and only through OpenAI's sign-in for open-source apps. Never use the Codex client ID or ChatGPT's own endpoints. Its tokens change on every refresh, so get one with `actions::chatgpt::token` for each request, and hold `changing` when you save an account.

### What Nanocrew reports

- The usage report has counts and names from fixed or public lists, never anything someone typed. A model that isn't on the public list is `other`, and an error has its type and place, never its message. A new field goes into `docs/telemetry.md`, `telemetry/src/report.ts` and `tests/fixtures/usage-report.json`, which both sides are tested with.
- Nothing is sent before the notice was on the screen of whoever runs the install, and what they see in Settings comes from the function that makes the real one (`telemetry::build`).
- Sentry only gets the words of errors we wrote (`error_reports::message`). So never put into an error of our own what someone wrote.
- Traces have everyone's words, so they're off until someone sets an address, and Settings tells everyone where they go. They leave only through `ai_traces`, which takes out keys first. Never turn on the framework's OpenTelemetry.
- Whatever goes wrong while sending any of them is a line in the log, never an error, or it would report itself.

### The web and other people's servers

- Requests to an address someone typed in must carry `Address::guard` or use the client from `Address::transport`, so they stay where that person may go. An address a server points to goes through `Address::follow` first.
- What a nano gets from the web without its browser goes through `services::public_web`, which never leaves the public internet and asks the rules again about every redirect.
- Nanocrew never pretends to be a person's browser to get at a page. Where a site turns programs away, use its own way in for them (`services::site_sources`), or have the nano go on elsewhere. Every other address that `actions::web_pages` tries goes by the rules like the page itself, and none is tried when the page's own may let someone in (`lets_someone_in`).
- A PDF from outside is only ever taken apart by `services::pdf`, in a process of its own with limits and without our settings. What `serve` does there must need nothing but the file. Pictures of its pages go through `PagePictures`, which marks them as a stranger's, keeps them in the same place in every step and never saves them.
- The only address of someone's own network that a search may reach is the one its install's owner saved (`actions::web_search`). A search goes to one service, once: when it fails the nano hears so, and no other service gets the words. Until whoever runs the install chooses a service, it's the SearXNG in Nanocrew's image (`services::search::built_in`), and off without that image. Never make one that sends the words to a single company the default. That SearXNG reads what strangers wrote, so it runs as a user of its own without Nanocrew's settings, and `docker/search/settings.yml` turns off its plugins, because one downloads lists at every start. Nothing about the install or who uses it goes along.
- Whatever costs money is counted before it is asked for (`web_search::pay`), for all of a `chain` together, never tried twice, and only for whoever pays unless they share it (`web_search::current_for`).
- A nano without a network never sends an address it chose where nobody looks: it has no `save_picture`, and on Never ask `Standing::decide` holds `fetch_page` back.
- An OpenAPI description is a stranger's file. `services::api::document` stops while it reads one with too much in it, and counts what's looked at afterwards: go through it with `Document::resolve` and `looks_at`, never with a loop of your own. `actions::apis` reads one at a time for the whole server, and a run never waits for that.
- An app in `services::apps` has its address from the service's own documentation, and answered there. What `services::registry` finds is a stranger's: it's only asked when someone searches, shows as not checked, and never gets into the list.
- When there are many connected tools, `ai::tool_catalog` only sends the ones a nano looked up. Never put them behind one tool that calls them by name: rules, cards and versions go by each tool's own.
- A nano only offers an app from that list (`offer_app`), at its own address or through Composio, as a card with nothing in it but our own words and the address (`app_offers::Offer`). While Composio is on, the card goes through there and also offers the direct way. An app that's connected both ways is used directly (`managed_apps::connected_twice`). For an app that isn't in the list, the card only leads to Composio's apps. What a nano calls it never gets on the card or to Composio, or it could send something out that way. Connecting it is for its owner alone, in Settings: in a shared space, the others only read whose turn it is.

### Connected tools

- Tools from connected servers are named `slug__tool`. Never name one of ours with two underscores in a row.
- What a connected server says is outside content: `ai::connections` marks it for the model, and nothing logs it. Its secrets only leave through `sign_ins::credential`.
- An app someone registered at a company is a `RegisteredApp`, and only that keeps its secret: a sign-in has its ID, and `registered_apps::with_secret` adds the secret when it's needed. It's only for the addresses and the sign-in of its `Registrar`, because a stranger's server can send people to a company's sign-in too.
- Composio's key is the whole install's, in `ComposioSetting`. It only goes to Composio (`Composio::may_get_key`), for people who may use it, and nobody can choose the sign-in `managed` for an address they type. Whether someone signed in is what Composio says when asked, never the address they come back with.
- A connected tool goes through `Standing::decide` like any other, by its own rule in `mcp_tools`, which belongs to one server's tool at one `fingerprint`. A tool that's new or changed asks in every mode, and so does one set to ask. A block or an ask in `approval_rules` wins over it, and nothing allows one by its name alone. What a server says about a tool, such as that it only reads, changes nothing.
- For an app that costs its owner money (`apps::is_costly`), every tool asks in every mode until they always allow it, except the ones known to be free, because a new or renamed one could spend too.
- A run keeps to the connected tools the model was told about when it started (`Gate::tell_about`), and an owner's yes to the version they were asked about (`Reviewed::version`).
- A tool's name and description are a stranger's words, so one its owner hasn't looked at as it is now brings in outside content (`unread_tools`). Looking at it ends that, also for chats that already had it. Until then a run that could see such a run gets a copy of its mark, never `outside`, which would stay. Answers and errors always count.
- So the connection's page must show everything a nano is told about such a tool, with hidden characters spelled out.
- An API that an OpenAPI description tells about is a `McpServer` of the kind `api`, and each operation is a `McpTool`, so every rule for connected tools holds for it.
- An API's key only goes to the address its owner confirmed, never to where the description is or to what that says later. `services::api::Operation` builds the request and never leaves that address. What decides where an input goes is part of the tool's fingerprint.
- A tool's name can say something else than what it does, so wherever someone reads about a call it also has the request itself (`Operation::shown`).
- A description can be anything, and many operations can share one huge part of it. So whatever `services::api::description` reads for each has a limit, and only one is read at a time for each person.
- Known limit: a chat reply from a connected server has no size limit, only the 30 minutes a run may work (`MAX_TIME`).

### Chat apps, mail and notices

- Everything from Telegram goes through `actions::telegram::inbox`. The transaction that acts on an update also marks it as handled, and `telegram::accounts` alone decides who a sender is.
- Files are fetched in a tick of their own, so `is_urgent` updates, a stop or an answer to a card, never wait for one.
- Messages leave through `telegram::replies`, which queues them, never straight through `Api`. An address of Telegram's API holds the bot's token, so it's never logged.
- Only a whole message counts as one of Telegram's commands. Any other `/name` is a message, so it picks a skill as in the app.
- A forwarded message is a stranger's words: its run is `outside` and `forwarded`, so ask `Run::is_owners_words`, not only for the trigger. It never picks a skill. A file someone sends without forwarding it counts as their own, as in the app.
- A Telegram card shows all of a call, with hidden characters spelled out, or it has no buttons. Pressing one goes through `runs::record_answer`, like an answer in the app. Work goes on while a card waits, so a message that joined a run goes with that run (`Run::joined`), not with whichever ends next.
- What's only true for one phone company belongs in `services::calls` or its own service (`Carrier`), and what people read names the one they picked. What it sends counts only after `Api::sent` or `Keys::signed` says it's from there. An address given to 46elks holds a secret, so it's never logged.
- Slack, WhatsApp, Teams, Lark, SMS and any app like them go through `actions::chat_apps` with tables that say which one a row is about (`ChatKind`). What's only true for one of them belongs in its service. Only `ChatAccount` decides who a sender is, and only with the workspace that's set up.
- Nothing is approved there: whoever wrote gets a link to the app, and a word like "yes" is a message.
- What people get outside the app has shared parts in `actions::messaging`, and each channel only draws and sends it. A message that waits for its answer there is a `MessageRequest`, saved with its run, with the link of the one channel it came from.
- `answers` decides which of them a run answers and what's new since the last time. It returns something once, so queue that in the same transaction. One run can answer messages from several channels, so `notices` gives all of them their turn before it returns. `asked` puts into words what a run asks.
- A page in Telegram is a link to it in the app (`messaging::page_address`), never the shared one. An app a nano offers is a link to its form in Settings.
- `actions::notices` is the one place that decides who hears about a run, and what the text gives away. A chain is told once, by whoever it began with and when all of it is done (`delegation::goes_on`). A run for another nano tells nothing of its own, except a question. A message from Telegram stays open until then too.
- Mail reaches a nano only through `actions::mail::inbox`, and only with `Verdict::Verified`, or once its sender passed it on in the app, which never counts for more than `Mail` and `Proof` say: a file only if `Proof::covers` it. `services::mail` decides that by what stays the same however the unsigned parts are read, so refuse what's in doubt.
- `Verdict::TextInDoubt` is for a mail whose sender, recipients and subject are proven but not how its text reads. It starts nothing: it waits in `actions::mail::waiting` until its sender, signed in, saw exactly the text its nanos will read. It's outside content after that too.
- Whatever a mail starts is outside content, never picks a skill, and runs at least on Auto, along its whole chain (`approvals::mode`). A routine it sets up keeps that (`OnBehalf::by_mail`) until its owner says it looks right or rewrites it, which a yes to the card that made it is not. An answer by mail is never one to a card, and a notice about a card has a link and nothing of what's asked.
- A stranger never gets an answer, whatever they send, or we'd send mail to whoever they name. Only a code someone got in the app makes one exception, once.
- A mail is written down before it's acted on, and what acts on it marks it in the same transaction. Fingerprints of all that's proven are saved then, also of what's refused or ignored, because it can come back changed. Reading starts after the newest mail whenever the mailbox's numbering isn't the one it was, and after a restore nothing older than that counts (`inbox::RESTORED`).
- Anyone can send mail in someone's name, so none that isn't proven may cost them one of theirs. `verify::hopeless` settles most from the list alone. One whose key can't be looked up (`Took::Unclear`), or that doesn't come out of the mailbox (`Took::Unread`), holds up no other, and gives up its place first when too many wait. Only one that's proven to be theirs does (`Took::Stuck`). What a round reads and looks up for one person has a limit. A note about a mail that's surely theirs goes in `MailAccount::lost`, which stays until they've read it, and never in `problem`, which the next forgery replaces.
- Mail leaves through `mail::outbox`, which keeps the finished letter, so trying again sends the same one with the same Message-ID.
- A mail server is an address the first account typed in. `Mailroom` looks it up, checks where it may be, and connects to exactly that, over TLS with a certificate this machine trusts. What the server says never reaches a page or the log, and neither does the password.

### Backups and the server lock

- Only one server process can use a database, because the runner and the feed live in memory. Only `serve` and `restore` hold the server lock (`services::server_lock`). `migrate` and `backup` work beside a running server, so they never take it. A server that starts during a restore fails at once, before it migrates.
- A backup has the database, uploads, the key and the nanos' workspaces. If you save anything anywhere else, add it to `actions::backups` and to the layout `services::archive` allows.
- An archive is a stranger's file until it's checked. A restored database only lists computers that belong to this install (`computers`), and whatever it leaves out is named to the owner.
- `backup` and `restore` never open `Sandbox`, because it reads the live database.
- A killed restore leaves the old data or the new, never a mix. Everything is staged first, in volumes with new names, and moving the database into place is the one step that switches over. Nothing opens the live database for writing before it's known to be whole.
- `docker/start.sh` finishes moving the key, and the next restore clears the leftovers. A starting server only deletes the copies in `.unfinished-…`, never a list of volumes or `.restoring`.
- A `.restoring` that has a key but no database means the backup is in place and its key isn't, so nothing deletes it. Only moving the database may leave it like that: the folder comes and goes with both in one rename.
- A computer that's replaced is only deleted once the switch has happened, and never when another database in that folder names it or can't be read. A key that gets replaced is kept beside the new one.
- Only one backup is made at a time. `backups::hold` is a lock beside the database, for the command too, and `BackingUp` says so to pages. A backup gets its name only once it's whole, and the server reads its own back first.
- A schedule only deletes files that a `BackupRun` of its own names with the same size and checksum, and only right after a new one worked.
- For as long as a nano is there, the newest backup with its files stays, and so do the newest from before the latest loss and from before the first loss on the computer it has now. `sort_out` works that out from the runs each time.
- Files were lost if a nano's volume is another one while its `Computer` row is the same. So a reset has to give it a new row, and a restore forgets every run, so the files that are there stay until someone deletes them.
- A `BackupRun` whose file isn't there is only forgotten once someone deleted that on the page, or after a year, if another one that old is still there. All there is to know about a file is saved in its run before it gets its name.
- A backup syncs what it writes as it goes, or every save would wait for all of it at the end.

### Computers and where they are

- Never run a model's command outside `Sandbox`, and never loosen the container's limits without a setting for it.
- All lanes of a nano share its computer, so only `Progress::end_commands` and the runner's recovery decide how a run's commands end. While another lane is at work, only what carries the run's `NANOCREW_RUN` ends (`Sandbox::interrupt_run`). Otherwise the whole computer stops, as it does when that fails.
- Whatever reads a file on a computer to change it holds `Sandbox::hold_edits` until it's saved, and so does whatever replaces one for a nano. Commands don't wait for that.
- Run a command that belongs to a run with `run_for`, or it can't be found. If the whole computer stops while it runs, it says so in what the nano reads.
- A computer isn't replaced because of its image, memory or another setting while a command or a step is under way there, or someone controls it (`Sandbox::keep_on`). Who only watches holds back nothing, and a different network always replaces it, so one that's turned off is off.
- The home folder of `nano` is a volume of its own, `{name}-home`, because tools keep their tokens there. Leave it out of the files people see, of backups and of what `actions::bringing` copies. A new volume of a computer goes into `Docker::remove` and `Workspaces::volumes`.
- Tailscale (`services/sandbox/tailnet.rs`) is off until someone connects a nano's computer with an auth key. The key goes to the script as its input, and is never saved, logged or on a command line. One without a tag is refused, because it would give a nano all that its owner may do.
- It runs as `tailscale`, with its state in `{name}-tailscale` and nothing let in. `nano` may use it, never change it or read its state, so never make `nano` its operator.
- `Computer::tailnet_by` says who connected it. A new computer has none, and `tailnets::leave` ends theirs when they leave the space.
- Known limit: a program that hides from that goes on until the computer stops. What a program that one run left there does later for another counts as the first one's, so stopping the other leaves it. A step of the browser or with a file that was under way may go on until its own time is up.
- `git` and `gh` can use the token of a GitHub connection (`actions::github_access`), once its owner turned that on (`on_computers`). Only a run for that person gets it, only for a nano that may use the connection, and not for work that a nano without it asked for. It goes to each command as its input, never on a command line or into a file, and `without_token` takes it out of what's shown.
- `docker exec` leaves out the umask that a container with an init has, so `Docker` puts one before every script and command (`with_umask`). Otherwise all users there could change each other's files.
- `SANDBOX_NETWORK=auto`, the default, is `none` on this machine and `bridge` at a provider, and only `Docker::new` settles that. Never make `bridge` the default here, where a nano could reach its owner's network with it.
- `Host` in `services::sandbox::docker` is one place a nano's container can be: on this machine, or in a machine of its own at a provider. Everything else about a computer is the same for all, so keep it that way.
- Looking at a computer must never wake its machine, and goes through `Docker::for_looking`, so it isn't what keeps one on either. Where a provider takes every command for use, `Looks` end after a while, so whatever decides something asks `Docker::is_running` instead. A screen counts as use there, because watching ends by itself.
- Whatever makes a start take time says so with `Start::is`, which pages show until the start is dropped.
- `actions::places` decides which place nanos use. The owner's choice wins, and without one the server's environment variables decide.
- A switch of place moves nothing: it holds `Runner::reserve` for every nano, and the old computers stay until the owner removes them. `Sandbox::close` keeps every computer from starting meanwhile, also one that nobody reserved, or it could stay on in an account nobody has a key for any more.
- `actions::bringing` copies files from an old computer, only when someone in the nano's space asks, or whoever runs the install does for all of them. Meanwhile no place changes and no old computer goes away. The archive is only ever unpacked inside the new container. A reset doesn't let them in again (`start_over_for`), or anyone could undo it.
- A computer is written down in `computers` before it's made, and crossed out once it's gone. `Sandbox` does both, so removing one always goes through it.
- A place its provider still has to prepare (`setup` in `computer_places`) is blocked until the `follow-place-setups` tick sees it's done.
- The disks that new machines on Railway start from (`railway/disks.rs`) are only ever made from the machine that was created for it in the same call, never from a nano's. An install only uses and deletes its own, which it knows by their names. Whatever goes wrong with one, a nano starts without it. Only a machine that was never on, or one from a disk without a single Docker volume, may be thrown away for that. One that Railway says failed can hold files, so only Reset deletes it.
- An image that names its registry and no digest is followed (`look_for_newer`): `prepare` asks the registry, and each computer downloads what's newer beside its work. Without an answer, everything stays as it is. An image that may only be on this machine is never looked for anywhere, and one that isn't `apart` isn't followed, because a move would lose what's outside `/workspace`.
- A computer goes on with an old image only if that's all that changed (`Docker::may_go_on`). A setting like the network, or an image that newly keeps commands from the browser, replaces it at once.
- Only whoever runs the install reads what a provider said, and only on a page (`places::told`). A nano never hears it (`told_in_chat`).

### The live screen and the browser

- The live screen is `http/handlers/screens.rs`, over `services/sandbox/screen.rs`. Everyone in the nano's space gets it, until they leave (`spaces::until_they_leave`), and only from our own pages (`is_from_here`), since a browser lets any site open a WebSocket. Watching never starts a computer.
- What a page sends goes through `FromPage`, which lets no key or click by from someone who only watches.
- Control holds `Runner::reserve_nano`, so the nano waits, and wakes the runner after. Its subagents go on, except where commands can reach the browser (`Worker::take_all`). Meanwhile `services::controls` ends everyone else's picture, live and still, because codes and messages can be read while they're typed.
- A nano must never be signed in here as anyone. Its browser says `BROWSER_MARK` in everything it asks for, and `refuse_nanos_browser` turns that away before the session, in every web route. A route that anyone may read can leave it out with `without_middleware`. `services::own_sites` only gives the nano a clear answer sooner, for wherever anyone in its space opens Nanocrew.
- Nothing a nano runs may reach its browser, at any time, or what it leaves there would still be at work when its owner takes control. Commands run as `nano` and the browser as `browser`, nothing runs as root, and sign-ins are in a volume of their own, `{name}-profile`.
- Whatever we run as `browser` only uses programs and files from the image or from `/home/browser`, opens no port, since any user can connect to one, and puts nothing private on a command line. `docker/computer/pipe.py` and `no_ports.c` see to the ports of Chromium and agent-browser.
- Only one script at a time uses the browser (`TAKE_TURNS`), and whatever it starts lets go of that lock. The screen takes a number at random, because a nano's own programs take the first ones.
- When agent-browser is updated, run the tests in `tests/sandbox.rs` again.
- An image without the label `nanocrew.apart` has none of that: commands there can read and move the browser, also while its owner was asked to use it. It keeps its sign-ins in `{name}-browser`, and `screens::show` lets nobody take control there before they were told (`EXPOSED`).

### Videos of a screen

- `record_screen` is the one tool for both of the nano's own screens, never a subagent's. Its answer says which one it records and with which tools, and stays short.
- Nothing that someone types with control, and nothing `sign_in` types, may be on a video. So both call `Sandbox::end_recording` first and stop if that fails. It asks the computer, never only `recordings`, which a restart empties.
- A recording belongs to one run and ends when that run stops working, also when it waits (`end_recording_of`).
- It runs as the screen's own user, and `record.py` closes the video by itself once `.recording/stop` is there. A signal to ffmpeg breaks it.
- Videos are in `recordings`, with their files beside the uploads. They're for everyone in the space, like the live screen, and no model gets one.
- `record_screen` only copies a video to its nano's files, and `show_video` only shows an MP4 from there. Everything else about editing is in `docker/computer/videos.md`, never in a tool's description. `tests/sandbox.rs` runs what it says.
- HyperFrames must stay silent: a new version needs a look at what it contacts, and at the settings for it in the Dockerfile.

### The terminal

- A terminal is `http/handlers/terminals.rs`, over `services/sandbox/terminal.rs`. Everyone in the nano's space may open one, by the same checks as for the live screen, and it ends when they leave or are logged out.
- It's for people. Never give a nano one, or let what's said there reach a model: `Standing::decide` doesn't see it.
- `Sandbox::terminal` takes a computer's name and maybe a command. That command comes from us, never from a request, and can be seen by all that runs there, so it holds no secret. Neither does the shell's environment, so no token goes in.
- Never save or log what's typed or shown. What's typed counts as seen by whatever the nano runs, so the page says never to type a password.
- It doesn't hold the nano back, and has no `NANOCREW_RUN`, so stopping a run leaves it alone. Whatever stops the whole computer ends it.
- Only typing keeps one open. What a program says doesn't, or it would keep a machine on that costs money.

### The coding computer

- Coding agents (`CodingAgent`) such as Claude Code and Codex run on a `CodingComputer`, one for each person, never on a nano's. `actions::coding` has all of it, `actions::coding_agents` what's different for each agent, and `coding::computer_of` only ever takes the person it's for.
- No nano gets a shell or a file there, or its name: the sign-ins are in its home folder, where every command could read it.
- People sign in with the agent's own program, in a terminal. Never take a password, code or token for one ourselves, never read its files, and never save or log what that terminal shows. We only ask the program whether it's signed in.
- Its terminal is always for whoever asks (`coding_terminals`), so its address has no ID. It says which agent to sign in to, and never which command.
- It's a computer without a nano. Whatever goes through all computers has to know that, such as `remove_leftover_computers`, `places::left_in` and `backups`.
- A restored database only keeps those this install already has. A copy would otherwise get into the original's, with the sign-in on it.
- A computer in another place starts empty, so a switch empties `CodingComputer::agents`.
- A nano only hands work over with `start_coding` and `continue_coding`, by the name of a `CodingWorkplace`. `workplaces::usable` is the one place that says which ones it can use, and only for the person it works for. The agent, the repository and the branch come from the workplace, never from that call.
- A nano adds, changes and deletes those for its person with `add_code_workplace` and the like, through `workplaces::set_up`. That always goes to the owner, in every mode (`Reach::SetsUp`), or it could stop itself from being asked. The card says all of it, also what's the usual where the nano said nothing (`newWorkplace` in `lib/coding.ts`). People read "code workplace" everywhere.
- Someone's repositories come from `github_access::repositories`, for them or for a nano that may use the connection. The token only goes to GitHub, and what it lists counts as outside content for a nano.
- A nano that can't use an agent is told what's missing (`Coding::guide`), or it says that there are none.
- Whether that asks is up to the workplace (`Reach::Codes`), in every mode, and no rule allows it for all.
- What runs there is the fixed script in `actions::coding_sessions`, with what `coding_agents` has for the agent, and everything else as quoted arguments. No agent gets MCP servers or its account's apps. Try a new one with a repository that names an MCP server, and see that it doesn't start.
- What an agent said is outside content, and a session belongs to its person and nano. Whatever ends a nano's work ends its sessions too (`coding_sessions::stopped` and `stopped_all`).
- What a card shows of a workplace is what a yes is for (`Reviewed::workplace`), and a session keeps the agent and the repository it began with.
- Everything one turn does there carries the session's `mark`, and `halt` ends all of that, also what was only about to begin. So use that, never only the command.
- `MAX_PER_MESSAGE` counts since the owner's last message, not for a chain, because each turn of a goal has a chain of its own. Otherwise a nano and an agent could keep each other going for good.
- How a session went is only for its person. `coding_sessions::without` keeps it from others' models, and finds it by its first words (`opening`), so those of an agent never change.

### People's own computers

- An `OwnComputer` is one person's, never the space's. `own_computers::usable` is the one place that says which ones a nano can use, and only for the person it works for. A new one is for no nano.
- `own_commands::can_run` says in which runs: a nano's own chat and that person's routines. Never a group, a subagent, another nano's request or a run that looks back.
- Nobody but its owner runs anything there. So `run_on_computer` asks each time or, once its owner turned that off, goes to the checking model, in every mode (`Reach::OnOwnComputer`). No rule allows it, and what a mail, a webhook or GitHub started always asks.
- A yes counts once, for the exact command on the computer with the key that was shown (`AskedComputer`). The tool compares that again before it sends.
- A command is sent once, with a number that's saved first. After a break, only ask what became of it. Never send one again.
- Whatever ends a nano's work ends its commands there too (`own_commands::stopped`, `stopped_in` and `stopped_all`), and `Aftermath` says it to the computer once that's saved.
- What's said there is outside content, and only for its person (`PERSONAL_TOOLS`). Never log it.
- `carry` answers nobody who hasn't shown a code or that they know our key. A code is only in the answer to whoever made it, never in a prop, a session, a log or a command line.
- A restore keeps only computers that this install still has, with both keys the same.
- `link/src/protocol.rs` is compiled into both sides, and people update the program late. So a change there has to work with the version before, or raise `VERSION`.
- `nanocrew-link` runs as its user, never as root, sends nothing to anyone but its Nanocrew, never updates itself, and ends every command after two minutes without the line.

### Pull requests

- Work on code ends in a pull request that its owner sees as a card: nanos and coding agents are told so (`PULL_REQUESTS` in `ai/nano_agent.rs`, `ABOUT` in `actions::coding_sessions`), and `pull_requests::made_in` and `notice` find those that nobody showed. Whatever else can open one goes through `pull_requests::show`.
- Changed lines can be huge and are someone's code. Never save, cache or log them, and never send them unasked: only `pull_requests::changes` loads them, for the optional prop `changes`, within its limits. What's over them is a link. In the browser only `useChanges` holds them, and only while the panel is open.
- A card is only for the run's person (`pull_requests::shown` and `open`), because their token read it. Only tokens that the nano may use for them count (`github_access::readers`).
- A title, a branch and a file's name are a stranger's words. The page reveals them, and no model gets them from us.

### The keychain

- A `SavedLogin` is one person's, never the space's. `keychain::usable` is the one place that says which ones a nano can use, and only for the person it works for.
- What's secret in one never reaches a nano, a prop, a log or an error. It only leaves through `keychain::open`, for `Sandbox::sign_in`, whose errors are always our own words (`why_not`).
- It's only typed on its exact origin, in a field that hides it, in a form that stays there. `type_secret.js` checks that and types in one go, and the browser is asked to forget it in the same script on the computer, or a run that's stopped could leave it there.
- Nothing is typed where commands can reach the browser (`keeps_browser_apart`).
- Whether `sign_in` asks is up to the login (`SavedLogin::asks`), in every mode. The checking model never says yes to it, and no rule allows it for all logins. Only the login someone just gave a run (`Run::given_login`) goes without asking, for the rest of that run.
- A nano asks for a login with `request_login`, which goes to the owner in every mode (`Reach::WantsLogin`). What they enter goes from the card to `keychain::give` in the transaction that answers it, for that nano alone and only for the site on the card. It never goes into a message, a draft or a chat app, where the card is only a link.
- Another site needs the password again and drops the key for codes, or a copied session could have a nano type them on a site of its own.
- Nanos never solve or get around a CAPTCHA. That's what `request_takeover` is for.

### Payment cards

- A `PaymentCard` is one person's, never the space's, and `payment_cards::usable` is the one place that says which ones a nano can use, only for the person it works for. People and nanos see its name, brand and last four digits.
- Its number only leaves through `payment_cards::open`, for `Sandbox::pay`. The security code is never saved. Its owner enters it for one payment, and `SecurityCodes` keeps it in memory until then, so a restart loses it and nothing is typed.
- `pay` always goes to the owner, in every mode and for every chain (`Reach::Pays`). No rule, "Allow for this request" or checking model says yes to it, and no subagent has it. Only `Answer::Payment`, from `POST /nanos/{nano}/payments`, is a yes to it. Never let the usual approval or a chat app be one.
- The first payment at a site takes a `Confirmation` for `Purpose::Pay`.
- It's always alone in its step, and fills in the card and presses the button in one go. A page may charge from the first digit on, so a yes to the fields and another to the button would say something that isn't so.
- A yes is for one card as it was, and for one page: its address, title, text, controls and when it was loaded (`OpenPage::stands_for`). `Sandbox::pay` looks once more. Never compare less for pages that change by themselves. Those are for `request_takeover`.
- Only fields on the page itself get a card, over https, in a form that stays on that site. No frame does, because nothing we can ask here says whose frame it is.
- What the page says and what the nano says about a payment are shown apart, and neither as proof.
- A `Payment` is saved before anything is typed. One that's still `Began` once it's over is one nobody knows the end of. Never try one again by itself.
- After a payment, whatever uses that site's page asks in every mode for 30 days, and any page does for the rest of the chain (`payments::paid`), because a site can keep a card.
- The number can show on a page. So whatever comes from the browser goes through `services::sandbox::hiding`, pictures are refused while a number shows, nobody else sees the screen while it's typed, and the browser leaves a page that still shows it. A new way to read the browser needs the same.
- A backup leaves cards out, because it also has the key to them. Anything new with a card's details goes into `backups::leave_out_cards`.
- A refused form is kept in the session unless its field is in `dont_flash` (`src/app.rs`). A new field for a card goes there too.
- Never build anything that takes a card's number from a chat.

### The desktop

- The desktop (`services/sandbox/desktop.rs`) is a second screen, only in an image with the label `nanocrew.desktop`. The label of a container's settings doesn't know of it, or every computer would be replaced.
- Its programs run as `nano`, so whatever runs there can see it all, and nobody may sign in to anything on it. That's why it has no browser, and links only open a message.
- The screen itself runs as `screen`, from the image alone, with no network (`no_network.c`), a fixed size and no settings that its programs can change (`OPTIONS`), or they could end it, make it huge or pass it on.
- Never let `nano` or `screen` near the browser's screen, or the other way around. Control of either hides both.
- Any of its programs can still end the connections to it. So the page makes one again by itself, and control ends with it (`LOST`). The screen draws the pointer into the picture (`with_drawn_pointer`), because a program chooses its shape and size.
- The nano's browser must never start anything of the desktop, or a stranger's document would be open next to its sign-ins. Every program and handler that the desktop's image adds is only for the group `nano`, and so is `xdg-open`, which Chromium hands every link and file to that it doesn't open itself.
- Watching never opens the desktop (`NOT_OPEN`).
- A nano uses it over the same connection as a page does (`hands.rs`), so its image needs nothing for that. There's a terminal on it: `use_desktop` counts as a command for every rule but a yes, and in `RUN_COMMANDS`. A command with `on_desktop` shows its windows there, and a block or an ask for `use_desktop` counts for that too.
- Each subagent has a screen of its own (`Desk`), which opens when it first uses it. `runs::execute` closes it with everything on it, however its run ends. That only keeps them out of each other's way: all of their programs run as `nano`, so it's no wall.
- Several screens run as `screen`, so find one by its socket (`-rfbunixpath`), never by its program's name alone. One for a subagent also needs its own session bus and profile for LibreOffice, or a program that runs already opens its window on another screen.
- Only whoever a subagent works for can watch its screen (`subagents::watched`), and nobody can take control there. Its pictures have an address of their own (`SUBAGENTS_DESKTOP`), so the nano never goes by one.
- When its packages or Xtigervnc are updated, run `tests/desktop.rs` again.

## Frontend

[DESIGN.md](DESIGN.md) says how screens look, which part to use when, and what we don't do. Read it before a new screen, and look at the result at 1280 and 390 px, in light and dark.

- Pages get their data as Inertia props and change it with Inertia visits. Don't add a client-side data store or `fetch` calls.
- Use `components/ui/` for controls, `Field` for labelled ones, `Choice` to pick one of a few and `Problem` for what went wrong. Start a missing one from shadcn/ui's Base UI version (`https://ui.shadcn.com/r/styles/base-nova/<name>.json`), with the first line the others have.
- Use the colours and text sizes from `resources/css/tokens.css`, never raw values, so both themes work. Text keeps a contrast of 4.5:1. A new text size also goes in `SIZES` in `lib/utils.ts`.
- What a chat shows is built from a few parts in `components/chat/`: `Message`, `ToolLine`, `ChatCard`, `Speaker` and `Timeline`. [DESIGN.md](DESIGN.md#a-chat) says what each is for. Anything new in a chat uses them, or says in `data-from` what it is, and `chat.css` sets the look and the space from that. Only people's messages are in a `bubble`. What a nano wrote is in `passage`s, on the page itself.
- Typing must never draw the chat again. Only what's in the message box uses `useMessage`, which changes with every key. What a chat is in uses `useOpenChat`, `useWords`, `addTo` and `answerWith` from `lib/message.ts`.
- What the server sends keeps its identity where it's the same as before (`lib/same.ts`), so `ChatLine` and the cards on the board, which are `memo`, are only drawn when theirs changed. Give those handlers that stay the same too. A long chat shows its latest lines first and the rest right after (`lib/gradually.ts`).
- `lib/activity.ts` decides which lines show and which calls fold, in a nano's chat and in a group. Whatever failed, needs the owner, shows a page or hands work to others never folds.
- No shadows in a chat but the one under the message box, and no colour beyond the nano's own, links, a status, logos and code.
- A nano can have any colour. Only `tint` in `lib/colors.ts` turns it into shades, and `tinted` in `tokens.css` into roles, so text stays readable. Never use `nano.color` for anything else.
- A nano's face is always a `Face`. An uploaded one is drawn anew by `pictures::redraw_face`, and only its space gets to see it.
- Never prefetch a page. A nano may ask for an OK between the pointer on its row and the click, and nothing reads the older copy again.
- `lib/theme.ts` gives the bar on top of the installed app the colour of the page under it. What can't use `tokens.css`, such as the page for no connection in `public/sw.js`, the manifest and `app.html`, repeats its values, and `logo.test.ts` compares them.
- What a page changes shows before the server has answered: a sent message (`outgoing` in `lib/drafts.ts`), a look, where someone is going (`lib/visiting.ts`). What's new in a chat moves in with `data-enter`, and `motion.css` has every movement.
- Code goes through `CodeText`, which gets the highlighter and the language only when they're needed. A new language is a line in `lib/highlighter.ts`. Code that waits for its owner's OK stays plain.
- Something that opens beside a chat is a panel: add it to `resources/js/panels/index.ts`. A settings page goes in `lib/settings.ts`, in a group that has others, and is made of `Setting`s. `Settings/Meetings` is a small example.
- React Doctor must report nothing. Never disable a rule, inline or in config. Fix the code.
- Who may use something is always a `NanoChoice`, folded, with all nanos on for anything new.
- Put logic in `lib/` with a `bun test` beside it.
- Many people open Nanocrew on a plain http address, where browsers have no `crypto.subtle`, `randomUUID` or clipboard. Try anything new there too, not only on localhost. Going back after someone else logged in is kept apart by `encrypt_history` where browsers can encrypt, and by `lib/goingBack.ts` everywhere else.
- `public/sw.js` caches nothing, so nobody sees an old version or someone else's things. It must work with pages of any version, because it takes over at once. Pages for people with only a link (`/p`) don't get it, nor the manifest.
- What a phone shares stays with `public/sw.js` until `lib/share.ts` says that it's in a chat or not wanted, because any visit after a deploy loads the whole page. It's only for whoever was signed in when it came (`sharesAreFor`), and it adds to what waits, up to a limit. Any site can send something there too, so nothing goes in a message before people saw each share by itself on that page.
- A page that follows the feed gets nothing any more after a deploy. `lib/updates.ts` loads a chat again when nothing is going on in it, and only says so on other pages, so never reload one yourself.
- The number on the installed app's icon is `toApprove`. Open pages keep it right (`useBadge`), and while none is open every notification brings it along (`waiting`, in `push::put`).
- What covers a page on a phone has a `BackCloses`, so Android's Back closes that first. [DESIGN.md](DESIGN.md#layouts) says how to stay clear of a notch and the keyboard.
- A choice, a switch or a deletion shows at once with `optimistic`. What just happened out of sight goes to `say` in `lib/toasts.ts`, and so does a failed save without a place for a `Problem` (`orToast`).
- A refused save goes to its visit's `onError` or its form's `errors`, never to the page's `errors` prop. Saves that happen by themselves use `inBackground` and `inTurn` from `lib/saves.ts`.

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
