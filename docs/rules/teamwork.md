---
paths:
    - 'src/actions/{delegation,shared_files,deliveries,managing,subagents,mentions,groups}.rs'
    - 'src/ai/team.rs'
    - 'src/ai/tools/nanos.rs'
    - 'src/models/{exchange,subagent}.rs'
    - 'src/http/handlers/{subagent_stops,vouches}.rs'
    - 'resources/js/lib/{teamwork,subagents,managing}.ts'
---

# Work between nanos

## Work between nanos

- `actions::delegation` carries requests and answers between nanos, as runs of their own. Nobody waits inside a run.
- What one nano says reaches another through `delegation::quoted`, never as the owner's words.
- Work for another nano goes by the strictest mode of everyone who asked for it, then and now (`delegation::on_behalf`), so a nano that must ask first can't get around that by asking a trusted one. The rules are the owner's, so they count for all nanos alike.
- A routine that such work sets up or changes keeps that in `on_behalf`, for its runs and all they set off, until the owner rewrites the instruction or presses "Looks right".
- A connected tool of a server that whoever asked first may not use (`Connected::lent_to`) goes to the owner in every mode, unless they always allow that tool. Everything stricter still wins.
- Nanos never see each other's computers. `actions::shared_files` copies files when a nano gives them, and `Delivery` puts them in a new folder on the other computer, in every place alike and never over a file. They count as outside content.
- What comes with a request or an answer is an `Upload` of the run that reads it (with a `folder`). What a group has, or an answer still waits for, is a `SharedFile`. So is what a nano gave the person in its own chat, which has only its run: `shared_files::giver_to` says who may open that. Their `path` is empty once a file is no longer kept, so check that before you use it. Rows only move from `shared_files` to `uploads`, which is why the sweep looks there first.
- Copying takes a while, so check everything again in the transaction that saves the files: Stop, whoever gets them, the limits and the room.
- What a nano gives a group is limited for each request, over all runs of its `chain` (`shared_files::given_for`), and `groups::missed` counts it once, so nobody can push out what others said. Messages only for people count on their own there, for the same reason.

- `tell_nano` is an exchange without `awaits_answer`. Nothing comes back, and what the other nano does is work of its own, so nothing waits for it. All other limits and rules are those of a request.
- A nano that names another one with an `@` in its reply to a group gives it a turn there (`Trigger::Mention`, from `groups::reply`). That's an exchange nobody waits for, so the mode, the mark and Stop follow it like any request. It's never the owner's words, and may be passed. Nothing else a nano says in a group wakes anyone.
- `MAX_MENTIONS` holds for all those turns of a chain together, because every one costs something and two nanos wouldn't stop by themselves.
- `MAX_ASKS`, `MAX_DEPTH` and `MAX_MADE` hold for a whole chain, or nanos could keep each other going for good. Whoever runs into one calls `delegation::reached_limit`, and the person reads it in the chat where the work began.

## Nanos that manage others

- `actions::managing` is the only way a nano touches another one. It looks at everything twice: when it's asked about, and in the transaction that saves it. A new kind of change goes through `prepare`, so both see it.
- Never let a nano change these: when nanos ask, rules, connections and keys, who may use a nano, `manages`, or itself. Deleting for good is only for people too.
- Such a call (`Reach::Manages`) goes by the mode, and to the owner in every mode once outside content is in sight. No "Always allow" covers it. A model or an effort that isn't what all of someone's nanos go by is the owner's to answer on Auto too (`NanoChange::for_owner`), because they pay for it and its provider reads what the nano does. A yes is for the exact `NanoChange` on the card.
- Others in the space see such calls, but never which providers someone has (`transcripts::keep_providers_private`).
- A new nano gets its maker's mode if the account's is looser. New words for a nano that asks less often than its writer go to the owner on Auto too.
- What a nano wrote about another is never a person's words. `written_by_nano` keeps that, for the prompt and the checking model, until someone presses "Looks right" for the text they saw (`nanos::vouch`).

## Subagents

- They never start subagents, ask other nanos, save anything lasting or use the browser. One that uses the desktop gets [a screen of its own](screens.md#the-desktop).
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
