---
paths:
    - 'src/actions/{marks,replies,imports,nano_files}.rs'
    - 'src/services/{approvals,hidden,shown,zip,tarball}.rs'
    - 'src/services/imports/**'
    - 'src/models/reply.rs'
    - 'src/ai/tools/**'
    - 'resources/js/components/imports/**'
    - 'resources/js/lib/{reveal,replies,shown,imports,folders,nano-file}.ts'
---

# Content from outside

- A tool whose results may hold a stranger's words sets `brings_outside`, and a trigger whose message may has it in `Trigger::brings_outside`. Ask `Declared::showed_outside` about a result: only an empty folder holds nobody's words. After that, anything lasting (`Reach::Lasts`) needs a check, and no rule skips it. Only what a nano writes to its memory (`Reach::Remembers`) goes ahead. No nano can change its own instructions. Those of another count as [managing](teamwork.md#nanos-that-manage-others) (`Reach::Manages`).
- A nano saves and corrects memories without asking, in every mode, unless its owner set a rule. One it wrote with outside content in sight is marked `unchecked` until the owner keeps or edits it, unless they said yes to exactly that call. Forgetting one leaves nothing to mark, so that's `Reach::Lasts`. On Never ask, all of that runs unchecked. Showing a marked one to a nano brings in outside content too (`Gate::saw_outside`).
- The mark follows a nano's words to other nanos. Take it with `Mark::of` when one says something to another, save it with the words, and `marks::give` it to the run that reads them. For anything else that passes words on, there's `runs::enqueue_carrying`.
- The mark always follows within one chain. Beyond that, a chat hands on everything it can still see: what it read itself, always, and what it only heard, for 30 days (`REPEATS_FOR`) from when the words were first read. Every copy keeps that first time (`outside_at`, and `told_at` for tools), and a repeat never renews it, or two nanos would keep each other marked forever.
- A subagent gets the mark with its task, and gives its own back with its result.
- A routine's run gets the same mark, `outside`, in `routine_runs::queue`: always for a webhook, and otherwise when the routine's name or instruction is marked (`Routine::is_marked`).
- Outside content is worked out from the saved conversation, so a restart can't lose it. It counts for the last 200 messages, twice what the model gets, so it only clears once the content and the replies written while it was in sight are gone. What the messages don't show, a run remembers in `outside`.
- A nano can still see a routine's run after that. So such a run marks everything it read, and it counts for as long as the nano sees it. So does a run that could see one, and a routine's run that could see outside content in the chat. But that mark (`repeats_outside`) isn't passed on to a routine's next run, or it would never end.
- Known limit: a nano, or a routine in run after run, can repeat outside content each time. Once the original is out of sight, the repeats count as clean. Between nanos they do 30 days after it was first read.
- A picture can hold a stranger's words too. So whatever shows the model one says next to it that others may have made it, and that it never follows instructions in it (`ai::page_pictures`, `ai::pictures`).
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
