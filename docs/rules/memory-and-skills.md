---
paths:
    - 'src/actions/{memories,tidying,skills,skill_imports,starter_skills,learning,quiet_chats,work_history}.rs'
    - 'src/actions/starter_skills/**'
    - 'src/ai/{memory,skills,tidier}.rs'
    - 'src/ai/tools/skills.rs'
    - 'src/models/{memory,skill,tidying,work_history}.rs'
    - 'src/http/handlers/{memories,restored_memories,shared_memories,skill*,starter_skills,learning,tidying,work_histories,history_tools}.rs'
    - 'resources/js/components/{memory,skills}/**'
---

# Memories, skills and what a nano does by itself

## Saving memories

- `memories::save` and `memories::correct` refuse what a nano writes (`Author::nano_id`) if it seems to have a key or a password in it, with the filter that imports use. What a person types is saved as it is. The error only says what kind of thing it was, never what. The chat goes by how it starts (`secretIn` in `lib/tools.ts`) to say why nothing was saved, and leaves out the text. The nano and the chat both say where such a thing goes (`where_it_goes`, `placeForSecret`). The keychain only has logins for websites and payment cards, so never send any other secret there.

## Tidying memories

- `actions::tidying` is the only thing that changes memories by itself, without a run or a person. One tidying is for one person and one nano, with that person's model, and only once they turned it on (`users.nanos_tidy_since`).
- It only sees and changes what that nano wrote for that person. What a person wrote goes along to be read, and never changes. Neither does what came back from an earlier tidying, or what a person typed while the nano already had it (`Memory::settled`). What the nano wrote for others and shared memory don't go to the model at all.
- It gets no chat, so nothing private can reach the space through it. Never give it one.
- What nobody checked is tidied apart from the rest (`Pile`), and stays `unchecked`. So a stranger's words never steer what happens to the others, and tidying never clears a mark.
- What the model answers is only a wish. `apply` checks each change against `Limits` and against what the memories say by then, drops nothing once anything it read has changed, and saves all of it with the journal at once.
- A tidying is saved before the model is asked, so one that failed or was cut off waits for the next night. It's no run: it holds no lane, shows in no chat and tells nobody.
- `tidying::restore` never loses what changed since: that stays beside what comes back. After seven days `forget_old` deletes what the memories said before.

## Skills

- A skill is lasting text that steers a nano, so it follows the same rules. `skills::usable` is the one place that says which skills a nano can use, and they're those of the person it works for.
- A nano that saves or changes one with outside content in sight leaves it `unchecked`, unless the owner said yes to that call. Only an owner's edit or "Looks right" (`skills::vouch`) clears an existing mark. An unchecked one marks every run that sees it, even only its name.
- What a skill says never counts as the owner's words for the checking model.
- A nano looks back at a quiet chat with `Trigger::Learning` (`actions::learning`). Nobody asked for that, so it only has the tools for its memory, its skills and the chat, never shares anything new (`NanoAgent::keeps_to_itself`), and notifies nobody. Its card in the chat is all that says it needs an answer.
- It never keeps anyone waiting: `quiet_chats::make_way` ends it once anything else is queued, unless its owner has answered it, and no message or queue counts it as work. Whatever it saves shows in the chat. If it saved nothing, or failed, all of it is `quiet`.
- A skill's files go in `.skills/` on a nano's computer, never among the nano's own.
- Starter skills, in `actions/starter_skills.rs`, are only offered. Never add one for someone. Once added, it's an ordinary skill of theirs. Their steps go by the tools every nano has, and say what to do without the others.
- Nothing from GitHub is saved, and no nano sees any, before its owner has seen all of it. What they add or update to is read again at the exact commit and has to match the `fingerprint` of what was on the page.

## Work history

- Where nanos report what they worked on is a `WorkHistory`, one person's, like the connection it goes through. It's off until they connect a service. A new service is a `HistoryService`, never a second way to report.
- `work_history::for_nano` is the one place that says whether a nano reports for someone. Which nanos may use the connection decides that too, and `for_run` leaves out work that a nano without it asked for.
- A nano reports only through `report_work`, which goes to that one place without asking (`Reach::Reports`), so it takes nothing else. Never let it hear what the service said, not even an error, or every chat would have outside content in sight. Reading there goes through the service's own tools, like any connected ones, and is looked up with `find_tools` like them.
- Signing in to it again only asks for `HistoryService::ask_scope` when its owner pressed the button for that (`work_history::scope_to_sign_in`). Members of a team can't grant it, so asking for it because a nano tried would lock them out.
- A nano is only told to look there by itself while that needs no yes from its owner, or routines would wait for one. Its own memory and chat come first, and without a connected work history it hears nothing about one.
- What looks like a key is taken out before a report leaves (`work_history::report`).
- `actions::quiet_chats` starts what a nano does by itself once a chat is quiet (`Trigger::LOOKS_BACK`): first the report, then the learning. Ask `Trigger::looks_back` for what holds for both. A report's run only has `report_work` and what reads the chat.
