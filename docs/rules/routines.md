---
paths:
    - 'src/actions/{routines,routine_runs,routine_cards,routine_checks,github_deliveries,webhooks,skipped_events}.rs'
    - 'src/models/{routine,schedule,timer,github_event}.rs'
    - 'src/services/github_payload.rs'
    - 'src/ai/tools/routines.rs'
    - 'src/http/handlers/{routine*,webhooks,github_deliveries}.rs'
    - 'resources/js/components/routines/**'
    - 'resources/js/lib/*routine*'
---

# Routines

- Start a routine with `routine_runs::start`, never `runs::enqueue`. It skips a routine that's still busy, also when another nano still works for it.
- Nobody may be watching what a routine started. So what that asks expires after 30 minutes, whichever nano asks, unless the owner is using that nano's browser just then. Anything else it asks after that is turned down at once. Other questions keep waiting.
- A routine has one `next_run_at`, the first of its `timers`. One run counts for all that are due, so change them through `Timers`, never `next_run_at` alone.
- A check (`routine_checks::look`) runs in the run, before its model is chosen, and only through `Sandbox`. What it found is `Run::checked`. A run it skips is `quiet` and never saves a prompt. Never put what it printed into `runs.error`, which nanos read.
- What a check prints is outside content, goes through `Sent` and is only there while the run lasts, like what a webhook sent. Only what a broken one said stays, for the run's own person.
- A tool that saves a check is held to the rules for `run_command` too (`approvals::sets_check`). A check that someone else shaped is marked, and gets no GitHub token.
- A routine with `wait_until` waits for something that happens once. Its runs carry a `Wait`. The first one that says something other than `groups::PASS` ends it (`routine_runs::ended`), and so does what the nano says to an answer it waited for. After too many failures no event starts it (`routine_runs::hears`), and `Cause::Deadline` starts the last. Nothing but its owner may keep that one from coming, so it waits while the nano is busy or held, and a broken check doesn't stop it.
- Something new that can start a routine is a `Cause`. What it brings goes through `Sent` and marks the run as `outside`. Check its signature over the raw body first, then whether it's for this routine, and only then the limit. What starts nothing goes to `skipped_events`, without what it said.
- An event from GitHub waits in `github_deliveries` while its routine is busy, because it won't come again. Whatever pauses or stops a routine calls `github_deliveries::forget`, as `delegation::stop` does for every chain. What changes which events fit calls `sort_out`.
- What a webhook or GitHub sent is only there while its run lasts. Whatever ends a run calls `routine_runs::forget_webhook`, as `finish` does.
- A new event from GitHub goes into `GithubEvent::ALL`, never into `USUAL`, so nobody's routine starts more often after an update. `GithubEvent::only` says which of its actions count. The rest starts nothing and isn't listed as skipped.
- Only an owner makes the key for a webhook or GitHub (`routines::make_key`). A nano can turn one on, and never gets to see its address or key.
- Save a routine with its `Author`. Text a nano wrote reaches the model as its own note, never as its owner's message.
- A run that nobody asked for (`Run::may_pass`) may say `groups::PASS` when there's nothing to report. `routine_runs::settle_down` makes it `quiet`, which keeps it out of the chat, the list of nanos, notices and what its nano sees. Its run history still has it. Never let that hide a failure, a reached limit or something it made.
- Routine runs get a small, separate share of the chat page and of what the model sees, in `actions::transcripts` and `actions::history`.
- Work counts as a routine's if one began its chain (`routine_runs::is_behind`), so nanos can't plan for each other without end.
- Anyone in the space may pause, stop, delete or take over a routine. Only its own person may start or change it, also through the nano.
- Taking a routine over (`routines::take_over`) closes its webhook and GitHub addresses, forgets what came in through them, and marks its words, also those an event must contain, until the new person has checked them. Only that person sees those addresses and what was skipped, and may open or close them.
