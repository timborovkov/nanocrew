# How it works inside

For whoever changes Nanocrew. [AGENTS.md](../AGENTS.md) and [the files beside it](rules) have the rules to keep. Here is how the parts work and why the rules are there.

## The parts

| Where                | What it does                                                                                              |
| -------------------- | --------------------------------------------------------------------------------------------------------- |
| `src/actions/`       | What Nanocrew can do: hire a nano, start a run, answer a card, save a page. Handlers and tools call these |
| `src/ai/`            | The nano agent, its tools, and the model a run uses                                                       |
| `src/services/`      | What reaches outside or lives in memory: containers, the runner, the feed, providers, connected servers   |
| `src/http/handlers/` | One small handler for each resource                                                                       |
| `resources/js/`      | The pages, in React. They get their data as props, and never fetch it themselves                          |

Everything saved is in one SQLite database and in files under `storage/`. The runner and the feed live in memory, which is why only one server process can use a database.

## The welcome

A new account starts at `/welcome`, which takes it through a model, what each model does, the place for computers, apps and a first nano. `nanos::index` sends people there until `users.welcomed_at` is set, by skipping it or by hiring or importing a nano.

- **Its steps.** `actions::welcome::way` works them out from what's there, so nothing has to remember how far someone got. Only whoever runs the install gets the one about computers, and hears what a provider said. Whoever may use the server's model isn't asked for one. Only those with a provider of their own get the one about what each model does. It has everything filled in, so it's never what's left to do. Each step has a path of its own, because Inertia would let a save that ends late bring people back to a step with the same path.
- **The check of computers** only asks whether the place answers (`places::check`). It starts nothing, because that can take minutes and cost money. So a computer can still fail to start, which the test in Settings finds out.
- **Trying out a model** is a real request for one short answer. It counts as that person's use, and their spending limit holds for it.
- **Its forms** are those of the settings. They lead back to the step of the welcome they were sent from. Someone who signs in elsewhere has no such trace when they come back, so that's saved with the sign-in itself. Another one that began in the settings still ends there.
- **What's left to do** is the shared prop `setup`, until someone puts the list away (`users.setup_ended_at`). After that no page asks for it. `wasAnswered` is apart from it, because the offer to install the app is for everyone a nano has answered, also those who put the list away or never had it. Accounts from before the welcome have both times set.

## A run, step by step

A run is one piece of work for one nano and one person. A message starts one, and so does a routine, a webhook or another nano.

- **Several chats at once.** A nano has a conversation of its own, its main chat, one per `SideChat`, one per group (`Seat`) and one per `Subagent`. `Run::conversation` says which one a run is in, and `groups::present` loads the nano for it. `Run::chat` says where people see the run, so a subagent's gives the chat it was started in. [More chats with one nano](#more-chats-with-one-nano) has the rest.
- **A call that needs an answer.** Blocked calls are refused, the checking model answers on Auto, and the rest make the run `waiting`. It doesn't hold up the others: `actions::waiting` sets its open step aside while the nano does something else in that chat, and brings it back once it's answered.
- **Messages meanwhile.** Between steps, `actions::steering` adds what the owner sent. Those messages' runs become `steered`, and go back to `queued` if the run ends before it says something to the owner.
- **No limit.** A run takes as many steps and as long as it needs. `ai::repeats` only stops one that keeps making the same calls and getting the same answers. It gets a last turn without tools to say how far it got, and has `reached_limit`.
- **Long conversations.** How much goes to a model depends on the model. `ChosenModel::limits` takes what it turned down before, then what its provider says, then the public list. Instructions and tools count too, and `ai::room` estimates all of it, corrected by what the provider counted for the last step. `Limits::full` says how long a chat may get, from the window and what the run's person chose (`User::summarize_at`). At two thirds of that, `ai::results` shortens what tools returned a while ago, and the nano can get it back with `read_result` in the same run. If that isn't enough, `ai::summary` has the model write down what the older part came to. What people wrote stays word for word. The run keeps the summary, only for its own person, and later runs start from it. While there's still room, a failed summary is put off, for more steps each time. Once there's none, it's tried like any request. If nobody gives one, the run goes on with an excerpt of the older part, which is never saved, and neither is a summary made from one, so a later run can still get a real one. Nothing in the chat is deleted.
- **Slow models.** A model that thinks, or sums up a long chat, can be silent for minutes. The HTTP client's usual 30 seconds would be too short for that, and the half hour a nano's request may take too long to wait for a dead connection. `providers::patiently` lets every request to a model be silent for five minutes, unless its own limit is shorter, so ask one only through `ChosenModel::apply`.
- **What was said before that.** A nano gets the last hundred messages or so, and finds the rest with `search_chat` and `read_chat`. The chat isn't summed up as a whole. A summary that goes on for good would keep every outside mark for good too, so each nano that ever read a web page would ask before everything. A search only brings back the marks of what it found.
- **A model that doesn't answer.** `actions::tries` decides what's next, by the `Remedy` of the error. What may be over soon is tried again up to three times: a busy provider, a timeout, an answer that broke off or can't be read, and one that says nothing before anything was done. After that, or at once when the account is empty or the key is refused, the run goes on with the backup model its person picked, until it ends. A request that was too long is sent again shorter. The run goes on from what's saved, so no tool runs twice and no message is there twice. What a provider turned down for another reason isn't sent again. The check of a goal is tried the same way, with the model for reviews if its person picked one, or else the one the run works with, and then the backup. If neither answers but may later, the goal waits a while, and after a few times its owner has to look. The checking model gets one more try right away, and then the backup checks.
- **Work for others.** `actions::delegation` carries requests and answers between nanos, as runs of their own, so nobody waits inside a run. In a group, a nano that names another one with an `@` gives it a turn in that chat, as a run with `Trigger::Mention`. Only being named does that: if every message woke everyone, one hello could set off dozens of turns. Every run remembers its `chain`: all that one message from the owner, or one run of a routine, set off.
- **Only for people.** A message in a group with `for_people` starts no run (`groups::post_to_people`), so nothing has to be stopped, queued or paid for. Nanos read it with `groups::missed`, like all they missed, with a line that says nobody asked them. It closes no question and is no answer to one, or the next real answer would go to everyone. The server refuses one that names a nano, by the same `mentions::read` that picks who gets a turn, because whoever names one waits for an answer. The page says so before it's sent.
- **Keep at it.** A `Goal` says that a message isn't over when the nano stops talking. The work stays ordinary runs in the nano's own chat. When one ends, `goals::run_ended` decides in the same transaction what's next: another run (`Trigger::Goal`), a wait, a retry or its person. A timer starts what waited and picks up what a crash left. Only `finish_goal` ends one, after `ai/checker.rs` had a nano with no memory of the work look at it, with the tools that need no yes. The words the goal began with count as its owner's for the checking model on Auto.
- **A question with options.** `ask_question` saves a `Question`, and the nano's turn ends as always. No run waits, so a restart, a queue or other work can't get in its way, and typing an answer needs nothing of its own. A click makes the next run in the transaction that closes the question, so two tabs can't send two. What was clicked is in `picked` instead of `prompt`, because the nano chose those words: a page it read could have put them there. The model gets the question and the option as data, and hears that neither allows anything. What comes of a click also keeps the limits of the work that asked, such as the stricter mode of a nano it was for, because otherwise a question would be a way around them. Later clicks in a chat say nothing about a routine's work or another nano's request, so the checking model doesn't get them there, just as it doesn't get what was typed. While a nano keeps at something, `ask_owner` takes options too, and a click wakes the goal like a message does. A nano that works for another one can't ask, because its answer goes to that nano, and the person may not even know that it's at work.
- **Subagents.** A nano starts them with its tools in `ai/team.rs`, and `actions::subagents` does the rest. Each works in the background, as a run with `Trigger::Subagent`. What it found comes back in a run with `Trigger::Report`. If the nano needs a result first, it ends its turn and goes on then. A subagent can't ask anyone, so it isn't offered a tool that would ask. On Auto that means the checking model never sees its calls. So on Ask and Auto it can search the web and look at files, and the rest needs a rule that always allows the tool. A search with an address, a number, a key or a long passage in it is turned down. Its nano is told what a subagent can use, so it doesn't hand out work that can't be done. One of the kind `Coding`, `Writing` or `Review` works with the model its person picked for that (`Specialty`), and has instructions of its own. A nano only hears that it should hand over such work if they picked one. A reviewer gets no tools that change files. A coder without them ends with all of its code, and its nano saves it, so what coders and writers say at the end may be longer (`SubagentKind::max_result`). The subagent keeps the name of the model that did its latest work, and only its person sees that.
- **After a crash.** The `recover-runs` tick queues whatever was cut off. The nano has to know what it had begun, but the framework only saves a step once its tools are done. So `actions::begun` saves it before the first one runs, and a trigger in the database puts the framework's version into that row, in one transaction. The step's ID stays the same. It also drops a reply whose connection broke, so `runs::follow` saves the words that did arrive, and the nano goes on from them. `services::server_lock` keeps a second server out when `serve` starts, and any server while `restore` runs.

A provider refuses a whole chat when a call in it has no result. Anthropic also refuses thinking that comes back after something before it changed. Both would leave a chat broken for good, so the rules about unfinished steps and `Thinking::keep_valid` have no exceptions.

### More chats with one nano

People can open more chats with a nano, beside its main one (`actions::side_chats`). Only `MORE_CHATS=true` shows them, until all that belongs to them is there: nobody can open one without it, and the sidebar has none.

- The main chat is the one every nano always had, in `nanos.conversation_id`. It has no row of its own and no address but the nano's. So nothing was written for it when others came, and nothing can delete it. A `SideChat` has a row, a conversation and the address `/chats/{id}`.
- All of them share the nano: its job, memory, skills, routines, computer, browser, apps, rules, mode, model and limits. Each has its own messages, summary, queue, unread mark, subagents, cards, questions and Stop.
- A run, a subagent, a question and a request to another nano each say where they belong with a `Room`: the main chat, one side chat or one group. It can't be both, and nothing saves one of them without saying which. Before that, each had a `group_id`, and every place that found none took it for the nano's only chat. `Room::MAIN` only ever means the main one.
- A nano's side chats use the same `Lane` as its main one, so they take turns. Only subagents work beside them.
- What comes from elsewhere goes to the main chat: mail, chat apps, routines, meetings, calls and what someone presses in an artifact. So does what another nano asks. Keeping at something and talking are only there too.
- A chat is named after the first words someone writes there, without asking a model. Until then it's empty, and only whoever opened it has it in a list. Opening another one leads back to it.
- Everyone who can open the nano can read, use and rename all its chats, and an empty one says so. Only whoever opened it, or an owner of the space, can delete it, and not while something goes on there. When they leave the space, the chat stays for the others.

## Whose work it is

Several people can write to the same nano. Each run spends one person's money, opens that person's accounts and follows their rules. So everything it uses comes from the run's `Person`.

What others can't see on the page, the model doesn't get either when it works for them. Otherwise they could just ask the nano.

## Search in all chats

`actions::search` finds what was said, for a person. It's in two steps:

1. **Which messages may have the words.** SQLite's FTS5 has two tables for that, `chat_words` and `group_words`, with the parts of three characters (trigrams) of each message. So it finds words in every language, also those without spaces between words, and in the middle of others. The tables have neither the text nor where in it a part is (`content = ''`, `detail = none`), which keeps them to a bit more than half the size of the text. So a few messages they name have all the parts, but not the words.
2. **What the chat shows.** Each of those is put together as its chat shows it to this person, with `Transcript::said` or as a group's line, and the words have to be in that. What a chat leaves out, such as a pass or an answer that never came, is left out here by the same code.

It only asks for the chats of the person's spaces: `nanos.conversation_id`, the side chats that someone wrote in, and their groups. What a nano reads in a group or gives a subagent is in conversations of its own, and nobody's search looks there. Chats with guests aren't even in the index.

Triggers keep the index right, so it doesn't matter what saves, changes or deletes a message. Two views say what goes into it. It's part of the database, so a backup has it, and an older backup gets one from the migration.

Words of one or two characters have no trigram. If all are that short, it looks through the messages themselves, newest first, until it has enough. With longer ones beside them, it only looks at what the index names. Either way SQLite compares them with a pattern that has every capital and accent of their letters (`any_way`).

Known limit: one search puts together at most 3,000 messages of each kind of chat. It only gets that far with words that many messages have where no chat shows them, such as in the addresses of links.

A result leads to `/nanos/1?around=…`, `/chats/1?around=…` or `/groups/1?around=…`. The page opens as always, and then goes to that message (`useArrival`), like a click on a quote does. If the page doesn't have it, it loads the part around it (`chats::around` and `group_chats::around`).

## Routines

Nobody may be watching what a routine started. That's why its questions expire, and why nanos can't plan work for each other without end.

GitHub sends an event once, so it waits while the routine is busy. Whoever calls a webhook can try again, so that is refused with a 409.

A run that nobody asked for may end with `groups::PASS` when there's nothing to report. `routine_runs::settle_down` then sets `runs.quiet`, and `quiet` in the `meta` of its messages. A chat and a nano only get the last few runs of each routine, so without that, a check every hour would push out the one run that found something. Two partial indexes skip quiet runs, because there can be thousands in a row.

A routine's check is a command that decides whether the model is asked at all. It runs inside the run, not before it: that way it takes its turn on the nano's computer, Stop ends it, a restart only does it again if it hadn't found anything, and the run history shows it without a list of its own. The price is a row for each look, as for every other quiet run.

Waiting for something once is a routine with a deadline, not a thing of its own. So it can look by schedule, by event and with a check, and everything that holds for routines holds for it. Only the end differs: the first run that has something to say is the last, or else the one at the deadline. When another nano or a subagent looks for it, what the nano says to their answer counts (`routine_runs::waits_behind`).

Reviews and comments from GitHub start a routine whoever wrote them, unlike for [coding agents](#pull-requests), where only a reviewer with write access counts. There a review is an order to an agent. Here it's only information, marked as from outside.

## Approvals

The owner chooses Ask, Auto or Never ask, and rules for single tools and sites. `Standing::decide` puts them together.

- Every tool checks again when it starts, because the rules may have changed since its step began.
- A click is bound to what the owner saw. A page can change between the question and the answer, and then the same button may do something else.
- The owner can correct a mail on its card instead of refusing it and explaining. `Declared::editable` names the texts that may change, for now only those of `answer_mail` and `write_mail`, and everything else on the card is locked: who gets it was checked, and a new recipient would need a check of its own. The change is saved with the answer, in `Reviewed::edited`, and used up with it. So a restart in between sends the changed text, and one after that sends nothing, because the nano has to ask again. If the step is cut off while or after the mail goes out, the nano hears that it may have been sent, and with which text. That's written down with the step right before (`transcripts::edited`), because the results of a step are saved together, once all of its calls are done. Until then, the chat shows the changed text from there.
- What was changed never goes into the call the nano made. Claude signs its thinking for exactly what follows it, and the nano would take the owner's words for its own. The framework runs the call with the new text (`Decision::edit`) and keeps that only with the result, where the chat reads it. The result also has the text for the model.
- When a card has several calls, one yes still answers all of them, with whatever was changed in any. Telegram shows the nano's text and only takes a yes or a no to that. Someone who wants to change it opens the app.
- `/approvals` gathers the cards of all chats for whoever they ask (`actions::approval_queue`), and answers them the way a chat does. Notices link there, because someone with many to answer shouldn't have to find each chat. There's no yes for all of them, since one only counts for what they saw. When a card goes or comes back, others slide under the pointer, so the page ignores a click right after that.
- A connected server can ask something before it goes on, such as Google before it sends a mail. The server keeps nothing open for that: it answers the call with a question, and wants the same call again with the answer. The framework can only wait before a tool runs, and this one ran already. So the run ends between two steps, the call loses its result and is open again, and from there it's a card like any other. That's what lets it outlast a restart. If the server stops before that's saved, the nano reads that the call wasn't done.
- While a nano waits for its owner to take over the browser, the page stays as it is, so they never type a password on a page they didn't expect.
- Work for another nano follows the strictest mode of everyone who asked. Otherwise a nano that must ask first could get around that by asking a trusted one.
- A nano that manages others can't make one with looser approvals than its own. What it writes into another's instructions stays marked as a nano's words, so it never passes for something the owner said.

## Tools on demand

All that's known about a tool goes to the model in each step. So a nano gets those that most chats need, and only the names of the others, which it looks up with `find_tools` (`ai::tool_catalog`). What it found or used comes with its next step and stays, after the tools it always has, so what's before that stays in the provider's cache.

- Our own are in `GROUPS`, by what they're for, and looking up one gets its whole group. A new tool that most chats don't need belongs in one. Some come right away when the nano is likely to need them (`NanoAgent::needed_right_away`): the ones for code once it has a workplace, and the board once it works with other nanos.
- Connected ones go along while there are up to 12 and they're short. Once there are more, they're looked up too. The answer keeps them apart from ours, because their descriptions are a stranger's words, and says which ones cost money. The instructions say by name which connection is the [work history](#work-history), because a nano that only had the names of its tools told its owner that it had no Timeline.
- A model may call one it knows by name without looking it up. The framework refuses that, but it counts as looking it up, so the next try works.
- `TOOLS_ON_DEMAND=false` sends all of our own right away. Most tests run like that, because they're about what a tool does. `tests/caching.rs` has those about looking them up, and `tests/evals.rs` tries it with real models. `what_every_step_starts_with_stays_short` fails when what goes along with every step gets much longer.

- No second model picks tools before each step. It would only see part of the work, cost a request each time, and empty the cache whenever it changed its mind.
- All of them are still there under their own names, each with its rule, its version and its card. There's no tool that calls others by name, because nobody could see on a card or set in a rule what that does.

## What a provider keeps of a chat

Each step sends the whole chat again, and a provider charges less for a beginning it still has. So the instructions, the tools and their order, and the earlier messages stay the same wherever nothing about them changed. What does change goes with the latest message: memories, skills, what subagents do. `tests/caching.rs` compares what's sent between steps and between runs.

`ai::caching` does what each provider needs for that:

- **Anthropic** only keeps what a request marks, also through OpenRouter.
- **OpenAI** gets a `prompt_cache_key`. Models before GPT-5.6 keep the beginning on single machines, and the key helps requests find the same one. Newer ones find it by themselves. For those, the key only keeps apart what people and chats have cached. So subagents of one nano don't share their instructions there. The instructions go first in the chat, as a `developer` message, also on a ChatGPT plan. From GPT-6.2 on, OpenAI reads its `instructions` field after the whole chat, and charges the full price for it with every step.
- **xAI, Mistral, Fireworks, Kimi and Together** ask for the same field, to have a conversation's requests end up at the same place. Most of them are connected by their address, so that's what decides.
- **OpenRouter** gets the key as `session_id`, for every model. It stays with one provider for each conversation, because another one has nothing cached. Without a key it goes by the first message, and that one changes when the memories move on to the next. For OpenAI's models it also gets a `prompt_cache_key`, which it passes on. OpenRouter also groups the account's own log by it.
- **Everyone else** gets neither. Gemini, DeepSeek and Groq do it by themselves, and their guides name no key. Cerebras only takes one for some of its models. Another server may refuse a whole request for a field it doesn't know, and that includes another address in `OPENAI_BASE_URL`. OpenAI's list for ChatGPT plans doesn't say whether they take the key, so it's left out there too.

OpenAI and xAI also keep whole requests and answers for 30 days, so that an app can go on from one by its ID. Nanocrew never does, so `Destination::tell` says no to that with every request to them (`store`), whatever it's for. They may still keep some for a while to look for abuse.

DeepSeek's own API refuses a step without the thinking of the ones before it, once there are tools. The framework can't send that back, so `tell` turns thinking off there. Through OpenRouter it stays on.

About the key:

- There's one for each conversation and person: a nano's own chat, each group, each subagent. What they send begins differently anyway, and OpenAI asks for no more than about 15 requests a minute with one key. A conversation does one run at a time, so it seldom gets there.
- It's a hash with `APP_KEY` of the conversation and the person, so nobody can tell from it who or which install it's for. It's never logged. After a restart it's the same, and a new `APP_KEY` only costs one miss.
- A summary doesn't change it. The key only says where to look, and a provider compares the beginning itself, so an old one is never used by mistake. The instructions and the tools a nano always has are still the same after a summary, and with a new key they'd be paid for in full again. Only tools it looked up in the part that's gone may be missing from the next run on, and they come last.
- Whoever checks whether a goal is reached gets one of its own for each check, because that takes several steps and has nothing to do with the chat.
- Checks of a call, summaries, tidying and trying out a model get none, because nothing follows on them.

## Limits on spending

`actions::spending` keeps what one person lets their nanos spend, and the switch that pauses them. Every model request goes through the `Meter`, so that's where both are checked, right before the request. Nothing that asks a model can forget it.

Sound and pictures don't go through the framework, so `voice::hear`, `readings::read` and `making_pictures::make` ask `before_asking` themselves.

### Pictures

`actions::making_pictures` has the model someone picked, and `services::image_models` knows how each provider wants to be asked.

- **Counted first.** `runs.paid_pictures` goes up before the request, in one statement that adds up the whole chain, like paid searches. So nanos that work at once can't both get the last one, and a failed one stays counted.
- **Asked once.** After a timeout nobody can tell whether the provider made it and charged. So the error says that, and tells the nano not to try again.
- **A task of its own** asks and writes down the cost, because Stop drops the run but not what the provider charges. The record is there before the request, without a cost, so a restart can't lose it. It goes again if nothing was charged.
- **What it cost** comes from OpenRouter and xAI with each picture. OpenAI and Google only say how many tokens it took, so their prices are in the code, and only models with one can be picked. Otherwise a limit wouldn't count them.
- **On a ChatGPT plan** `actions::plan_pictures` has Codex make it with the tool it has built in, as OpenAI's own way to do that on a plan. A fixed script on the coding computer takes the newest file from Codex's folder for that thread and prints one word. `PictureModel::need` says what's missing, and until then nanos don't have the tool.
- The computer is turned on before that, because a picture that can't be saved is paid for all the same.

A run never waits for the price list. When it's slow, runs go on without it for ten minutes, but what works out the costs still gets it, or a limit would count too late. Before each request with a limit, `before_asking` prices what's already written down with the list the server has. `tell_reached` finds who reached a limit in a tick of its own, because their routines stop without a run that could say so.

## Content from outside

A stranger can write words that read like orders: on a web page, in a file, in what a connected service sends back. The model can't be relied on to tell them apart. So Nanocrew remembers when such words were in sight, and checks whatever would last longer than the chat: routines, skills, instructions. Memory is saved without asking, because nanos write to it all the time, and a card for each fact would teach people to press yes unread. What was saved with such words in sight is marked instead, and brings the mark into every chat that sees it, until its owner has looked at it.

The mark goes along when a nano tells another what it read. A copy keeps the time of the first reading. If a repeat renewed it, two nanos would keep each other marked forever.

### A nano as a file

Someone can save a nano as a file and give it away, and `docs/nano-files.md` describes what's in one. `actions::nano_files` collects it, `services::imports::nano_file` writes and reads it, and from there it's an import like any other.

- **From a list, not by taking things out.** `NanoFile` has a field for each thing that may leave, so a new column on a nano or a routine stays here until someone adds it on purpose.
- **Who may.** A file goes to people outside the space, like a shared page. So it's for whoever hired the nano and the space's owners. The others can read the nano's profile, but not give it away in the name of all.
- **Whose things.** A skill and a routine are one person's, so nobody else can give them away, and the page only counts those of others. The space sees all memories of a nano, but one that was saved for someone may be about them, so only that person can let it go. That goes by who changed it last, because nothing else is saved. The profile is the space's: it goes in whoever wrote it, and the page says so if that was someone else, or a nano and nobody said yet that it looks right.
- **What's still marked stays.** Its owner hasn't read it, and in a file it would look like their words. That includes a routine that a mail or another nano led to (`on_behalf`).
- **Private runs** need no rule of their own, because nothing of a chat goes in. What a nano remembers from one is a memory for that person, and they see its text before they tick it.
- **What was seen.** The parts have IDs by their order, and `seen` is a hash of all of them after cleaning. If a nano saves a memory meanwhile, the page shows everything again and nothing is ticked.
- **Only when asked.** Looking for keys takes a while and happens one at a time. The page also reads itself again whenever a nano does something, so what could go in is a lazy prop. Someone may have waited long for it, so both answers check at the end whether they still may.
- **Schedules** are written as a `When`, not as a cron expression, which can't say the 31st of a month that has none, or one time only.

## Tidying memories

A nano saves facts one at a time, so after some weeks its memory says things twice, or says what was true in spring. All of it goes into every chat and has a limit. So at night `actions::tidying` has a model go through it.

**Whose model.** Memories belong to the space, but a model belongs to one person: they pay for it, and their provider reads what it gets. A memory has the person it was written for, so that's who tidies it. Each person's part is tidied apart, with their model, and only if they turned it on. The nano's owner doesn't tidy for the others, because then they'd pay for them, and send what those said to a provider nobody asked them about. The price is that the same fact saved for two people stays twice.

**Why it reads no chats.** The [look back](#skills) at a quiet chat already saves what's worth keeping. A chat can hold what only its person may see, such as a call, and a memory is for the whole space. With only memories to go by, there's nothing private that could get out.

**What nobody checked** gets a request of its own. In one with the rest, a stranger's words could talk the model into dropping a memory that's in their way, and whatever it wrote would need the mark. The model doesn't have to know any of this, because the two never meet.

**Limits are in code:** at most 10 texts, and a fifth of the memories may go, but at least 2 and at most 20. Merging three into one takes two away. Whatever is over that, names a memory it didn't get, or is about one that changed while the model thought, is skipped, and the rest is done. Only once anything the model read has changed or gone, no memory is dropped that night: it may have been in the way only because that other one said the same. A rewritten memory keeps the date of the newest one in it, or it would look fresher than it is.

**When.** From three at night by the clock of whoever it's for, or once the server is back. There have to be five memories it may change, and something new among them since the last time. `tidy_next` begins one each minute, so a server full of nanos doesn't ask all at once. It isn't a run, because it needs no tools, no computer and no chat: this way nothing waits for it. The row in `tidyings` comes before the request, so after a crash that night counts as used, and nobody pays twice.

**The way back.** For seven days, anyone in the space can have the memories from before again. Something may have happened to them since: a person corrected a merged one, or said it looks right. Then that one stays, and the ones from before come back beside it, because we can't know which is wanted and a double is easy to delete. If there's no room for all of them, nothing changes and the page says so. What came back is `settled`: no tidying touches it again until the nano rewrites it, or it would be undone the next night. Someone who types what the nano remembers already hears that it's saved, so that one is `settled` too, or tidying could change what they typed. What came from an import counts as its owner's.

**In a file.** A [nano as a file](#a-nano-as-a-file) has what its memories say now, and nothing from before a tidying. The mark, and whose a memory is, decide what may leave, and tidying changes neither.

**It starts off.** It spends money while nobody is there, and changes what a nano knows. Looking back at a chat does the first too, but says in the chat what it saved. This has only its journal, so someone should have decided on it. Asking for an OK before each change isn't there: people would have to answer for what they don't remember being saved, and undoing it is one click.

## Skills

A skill is the longest-lasting way to steer a nano, and its files can hold scripts. That's why its owner reads all of one from GitHub first, and why what's saved has to match exactly what they read.

A nano also writes skills itself. It's told to do that while it works, but a model busy with a task often forgets. So once a chat has gone quiet, `actions::learning` has it look back, in a run with `Trigger::Learning`. The idea is from Hermes Agent, which does the same beside the chat. Here it's an ordinary run in the nano's own chat, so approvals, limits, the marks and Stop need nothing of their own. What it saved stays in the chat, because the owner should see it and can say "undo that". Without anything saved, all of it is `quiet`.

`actions::quiet_chats` starts such runs, because [reports](#work-history) come about in the same way. It never keeps anyone waiting: `runs::start` ends it when there's other work. It covers what happened since the last look that wasn't cut off, but only starts after something new, or one that was stopped would be back a minute later.

## Work history

Nanos report what they worked on to a place their owner chose, first The Timeline. An ordinary connected app wasn't enough for that: a nano would only write there when told to, and each note would need a yes.

So once a chat has gone quiet, the nano looks back at it in a run with `Trigger::WorkReport`, before it looks back to learn. That run has `report_work` and the tools to read the chat, and nothing else. A nano that coordinates all others could have done this instead, but it couldn't see their chats with their owner.

`report_work` is our own tool in front of the service's. The service's answer is a stranger's text and would mark every chat that was reported as having seen outside content. So the nano only hears our own words about how it went. It needs no yes, because the owner turned it on for this one place. The connection itself is an ordinary `McpServer`: which nanos may use it is also who reports, and reading there goes through its own tools and their rules.

Another service is a new `HistoryService` with its address, the tools for searching and asking there, and how it takes a note in `work_history::note`.

## Artifacts and lists

Everything a nano makes to look at is an artifact, and the code calls all of them pages, because those came first. Nothing in one can get to the app, or have the browser of whoever opens it ask a stranger's site for something: a page is data, a document is Markdown that we draw, code is text, and a drawing is only shown as an image. HTML does run, in a frame that keeps it apart. Artifacts can be public. A list never is.

A nano gives an artifact's source itself, or the path of a file on its computer, which is copied. That saves it from writing out what a script or a subagent has already written. Known limit: someone who has a rule to be asked first only sees the path on the card, not what's in the file.

### Spreadsheets

A spreadsheet's source is JSON with each row on a line of its own, so a nano can read a long one in parts and change one row with an edit. What it writes is put into that form when it's saved, and a CSV file becomes one with a single sheet.

The server only checks the shape, the limits and which functions a formula uses. What formulas come to is worked out in the browser each time, so a nano doesn't see it. Known limit: it has to work out a figure itself before it names it. Whoever changes cells keeps them in the browser until they press Save (`DRAFTS`), because each save is a version and only the last 50 are kept. If the nano saves one meanwhile, theirs can't be saved over it. Rows can't be put in between others there, because every formula that names a cell below would have to change.

### Comments

What people say about an artifact is in `artifact_comments`, each with the version they saw and the `Spot` it's about: words, a cell or a point of a drawing. Words are kept with a little of what's around them, not with a position, because a new version moves everything. The browser looks for them in what it shows (`findWords`), without counting spaces, and marks them with the CSS Custom Highlight API, so nothing we draw has to change for that. In HTML only the frame knows what's selected, so its script says so with `postMessage`. Known limit: words in HTML have no mark there, and clicking such a comment doesn't scroll to them.

A nano hears of comments when it looks at the artifact, or when someone presses **Send to** it. That writes an ordinary message, which only has the artifact's number: a message counts as its sender's own words, and comments can be anyone's. `look_at_page` has the comments, and they count as outside content unless all are by the person the run is for. What's been shown to the artifact's own nano is marked as seen, so the button only offers what's new.

Who wrote a comment is its `Author`: a `Byline` for someone inside or a nano, or a guest's number and name. What guests get is in `artifact_comments::for_guests`, for their page and for what the nano tells them alike. `pages.comments_since`, which an invite sets together with `guests_since`, says after which comment that starts, and an answer counts as what it's about. It leaves out the words a comment is about when guests can't have seen those: in a version from before, or in a list. It also leaves out what's around them in anything but a document or code, because whoever picked them doesn't see that it goes along. Guests don't hear whom a nano worked for when it answered, and those who can only look don't hear its name. Known limit: a comment from after the first invite keeps its words for all guests, also for one who joined later and can't open that version.

### An artifact as an app

`/pages/{page}/app` shows an artifact without its chat, in the same parts as beside it, so HTML stays in the same frame. A guest has the same at `/guest/{page}/app`. Each has a manifest next to it (`actions::page_apps`), whose `id`, `start_url` and `scope` lie under the artifact's own address. So on a phone it's another app than Nanocrew, whose scope is everything.

- Icons come from `/app-icons/{colour}/{sign}/{size}`, which everyone may open, because phones and Google's servers fetch them without a login. The address has a colour and the first letter, and nothing about the artifact.
- A title is what a nano or a stranger wrote, and a home screen shows it without anything of ours beside it. So `page_apps::name` takes out what can't be seen, and puts "Artifact:" before a name that reads like ours, also with letters that only look the same.
- A pin is a row in `pins`, in one order with someone's nanos and groups. It stays when the nano is archived, because the artifact still opens.
- A window that the manifest opened keeps in its session storage that it's the artifact's (`lib/own-app.ts`). Notifications, what a phone shares and the number on the icon are Nanocrew's, so they leave it alone. The window says so itself when the service worker asks, because its address can't: Nanocrew's own window shows the same page.
- A guest's cookie has the path `/guest/{page}`, so the manifest is fetched with it (`use-credentials`), and a stranger gets a 404.
- Known limit: Chrome and Edge count every address in the scope of an installed app as that app. With Nanocrew installed, they don't offer to install an artifact. The guide says what works then.
- Known limit: Apple copies a site's cookies into an app on the home screen, but doesn't say which. A guest's app that wasn't given theirs asks for the link they were sent (`PasteLink`).

### Guests

People without an account can join one artifact (`actions::guests`). A guest is a `PageGuest` and never a `Person`: no policy lets one in. What they may do is their `GuestRole`.

- A link is `/guest/{page}/join#{token}`. The page sends the token, so no log or referrer has it, and only hashes are saved. Until they say their name, the session keeps the hash. `join` counts the use in the same statement that checks whether the link still works, so two people can't take its last one.
- Joining makes a new secret, in a cookie whose path is that one artifact. So whoever sent the link doesn't know it, and a guest of one artifact is a stranger to the next.
- `know_guest` is the only way into everything under `/guest/{page}` but joining. It finds the guest by the cookie, and hands over a `Visit`. That's all those handlers work with, so they can't name another artifact or someone else's data. Anything else is a 404. Being signed in changes nothing there.
- `Visit::save` reads the guest again in the transaction that saves, because they may have been removed or got another role while it was on its way.
- A guest's page listens at `/guest/{page}/feed`, only while it can be seen. `guests::Following` lets through what's about their artifact and nothing else, and looks in the database as soon as guests changed, and every few seconds besides. So access ends at once, also when a deleted artifact or space took the guest with it. The page then asks again, and gets the 404.
- A guest has up to five open lines (`services::guest_lines`), and a sixth ends the oldest. An event that something was saved goes on without a look in the database, because it only has the page ask again.
- Removing someone ends the link they came by, and so does taking away what they may change. Otherwise it would let them in again as what they were.
- An editor can open only versions from `pages.guests_since` on, which an invite sets while there are no guests and no links. So what it said while nobody from outside could open it stays in the space. `Visit::may_open` is the one place that says so, for what's shown, its pictures and what can be restored.
- An admin works with a `Visit` too. Whatever they decide goes through `Visit::while_may`, which looks at their role in the same transaction. Both they and the space end in `add_link`, `give_role` and `take_out`, and a `Decider` says who pays: the member, or the admin's own payer. No link has the role, and only a member gives it. Links made by an admin have their `guest_id`, so they go with them.
- An admin's page hears whenever guests changed, and everyone else's only when their own role did.
- Another nano of the space looks at an artifact without asking anyone. What more it may do is its `NanoRole` in `page_nanos`, which only people set. Every tool that changes an artifact finds it with `find_for`, and names the role that takes.
- Known limit: an artifact that puts shared data into its page as HTML runs what a guest wrote, for everyone who opens it. The frame keeps that from the app, but not from the other person's own part of the same artifact. Nothing can check a script for it, so nanos are told to use `textContent`.
- Known limit: what a guest's browser already has can't be taken back.
- Known limit: who someone is rests on the cookie. Whoever copies it is them, until they're removed.

#### What guests write to the nano

`actions::guest_chats` has what a guest and the nano say to each other. Each message is a run with `Trigger::Guest` and `runs.guest_id`, for the `Person` in `page_guests.invited_by`. So the model, the key, the limit on spending and the approvals are that person's, and the guest is only who it's about.

- Such a run is made apart from all others. `Kit::for_guest` reads no memory, skills, history, groups, connections or files, and `NanoAgent::for_guest` has its own instructions (`ai::guest`) and its own tools (`ai::tools::guest`). None of them takes an ID, so none can be about another artifact. Each looks the guest up again, in the transaction that changes something.
- A guest has a conversation of their own, in `page_guests.conversation_id`. Everything that means "the nano's own chat" leaves out runs with a `guest_id`.
- It works in a `Lane::Guest` of its own, which never starts the computer, so guests don't hold up what the nano does for people of its space, nor what someone does with its computer (`Runner::reserve_computer`). At most two guests of one nano are answered at a time.
- All of it counts as outside content from the start, and so do the versions it makes. The checking model never decides about a guest's run: what the rules let through goes ahead, and the rest waits for the payer. Changing the shared data or the artifact doesn't ask by itself, because the guest could do as much by hand or take it back.
- How often someone may write is counted in `guest_messages` and not by runs, because those can be deleted. `send` checks the role, the payer, the model and both limits in the transaction that saves the run. Besides each guest's own limit, all guests of an artifact together get ten times as much, because one link can let in many.
- A message of a guest takes up to 30 steps (`Repeats::for_guest`), because the limits only count messages.
- OpenAI's terms don't let a ChatGPT plan answer anyone but its owner. `ChosenModel::may_answer_guests` leaves out its provider, and looks at the backup instead.
- Whatever ends a guest or takes their rights away also ends their runs (`guest_chats::end`). `sweep` deletes conversations that no guest has any more, after the row that held them is gone.
- When someone else begins to pay, the conversation starts over, so they never read what was written for the one before.
- Known limit: the payer can read the names of tools and their results in a card that waits, which has what the guest wrote. That's who the guest was told reads it.

### HTML

A nano may have read something from a stranger before it wrote HTML, so its scripts count as a stranger's, and may know private things. What they mustn't do is act as the person who looks, or send anything out.

- `/p/frame` is an empty page. It has a `Content-Security-Policy` with a sandbox, so what runs there has an origin of its own, and gets to no cookie, storage or page of ours. The same policy lets nothing load or leave, except libraries and fonts from a few well-known places (`sources::SCRIPTS`, `STYLES` and `FONTS`), the same ones as in Claude. Whoever runs the install can turn those off (`actions::libraries`). Pictures never load from an address, because that could carry anything to anyone. The page around it hands over the source with `postMessage`, and the frame writes that into itself, so no address has a nano's markup.
- A picture that HTML names by its path on the nano's computer is redrawn and kept with that version when it's saved. The source then has its key (`picture:…`), so the code stays short for people and models. The browser gets the pictures beside the source and puts them in as `data:` (`withPictures`), because the frame has no cookies to ask us for one.
- That policy can't keep a frame from going to another address, which could carry anything in it. `frame-src 'self'` on the page around it does, so every page of the app has that.
- For the same reason, a link in it doesn't open. The page around it shows the whole address, and the person decides.
- A script can go on for ever, and in some browsers that freezes the tab. So HTML only runs once someone opens it, never in the chat. If a tab never got to say that it stopped, it asks before it runs that again (`lib/frames.ts`).
- It can remember things (`artifact_entries`), and the frame gets no closer to the server for that. Its own script gives the HTML `nanocrew` and a `localStorage` before anything of a nano's runs, and asks the page around it with `postMessage`. That page saves with an ordinary visit, as the person who's signed in or as the guest whose cookie it has. There's no way to name anyone else, and `actions::artifact_data` is the only place that reads these. What one person has there never gets to a nano, because its model may be another person's.
- Entries are saved one by one, each with a version. A change to what everyone shares has to name the version it goes by, so the second of two people hears `Conflict` and `update` starts again from what the first one saved. For what's only theirs, the last one counts, because `localStorage` has no versions. A version goes by the clock, so a key that was deleted and made again isn't taken for the old one.
- The feed says only that an artifact saved something, to the space or to just that person. The open page then reads `artifactData` again and hands it to the frame, which goes on running. An answer that was overtaken is told by `as_of`, and one about another artifact by `page`.
- The page around the frame sends one request at a time (`lib/artifact-data.ts`), with all that came meanwhile. After a few in a row it waits half a second between two. A request saves all or nothing, so one that's refused is split until only what's wrong is left out.
- Data belongs to the artifact, not to a version. So an older version sees it but can't change it, or it could undo what a newer one made of it. There's no way back to an old value: with several people, going back would undo what the others did since.
- Nobody but the browser knows what breaks in it. So the frame's own script listens for errors, failed promises, `console.error` and what didn't load, and tells the page around it with `postMessage`. That page reports them with an ordinary visit (`lib/artifact-problems.ts`), and `actions::artifact_problems` keeps up to 20 for each person, of the newest version only. An error can hold what someone typed or what the artifact keeps for them, so they're only for whoever they happened to, and for the artifact's nano in a run for that person. `transcripts::keep_private` takes them out of what others in the chat and their models get. Whoever wrote the HTML chooses what its errors say, so they count as outside content, and the message that **Ask to fix** writes has none of them: what a person sends counts as their own words.
- A nano hears of clear mistakes in the code when it saves it (`actions::html_checks`). They're counted again each time, never saved, and never repeat anything of the source, so they bring in nothing from outside.
- It can put together a message to its nano, and only a person can send that. The frame asks with `postMessage`, and the page around it shows the whole text in a bar of its own (`OfferBar`), where nothing in the frame can draw or click. What `readOffer` made of it is what shows, and Send posts exactly that with an ordinary visit. The artifact decides when the bar appears, so Send only works after a moment, and a second offer is refused while one shows. Characters nobody sees are spelled out in the bar (`reveal`). The frame hears whether it was sent and nothing else.
- Such a message is a run for whoever sent it, with their model, limits and approvals, and with a trigger of its own (`Trigger::Artifact`). Their press says that the nano may read it, not that they wrote it: anyone who can put words into the artifact, such as through the part everyone shares, can shape the message. So it counts as outside content, the nano reads it inside a tag that says where it's from, and the checking model never gets it as the owner's words. On Auto, what needs a check then asks the person. It waits its turn in the nano's own chat, where everyone in the space sees it with **From an artifact** above it.
- Known limit: an error comes without its line. Browsers count from the start of each script, and don't say which script it was.
- Known limit: of an error inside a library from another site, browsers only tell "Script error."
- Known limit: a script can copy what it knows about one person into the part that everyone shares. Nothing can tell that from what it's for.
- Known limit: a script can ask one of those places for a file whose name says something. Only that company sees the request, but jsDelivr and npm count downloads in public, so a package made for it could give away a little.
- Known limit: no browser has a policy against WebRTC, which can reach any server. The frame takes it away from the HTML, but a script made for it can get it back from a frame of its own (`srcdoc`), and send out a little that way.

Several people work in a list at once. A version on each record keeps one from overwriting what another just wrote. Deleting can be undone and changing can't, so the rules are stricter for changes.

## The web and connected services

A connected server can change its tools at any time, and can call a tool anything. So an owner's rule belongs to a tool as it was when they looked (`fingerprint`), and nothing a server says about a tool makes it safer. For a service that costs money, every tool that isn't known to be free asks, because a new or renamed one could spend too.

Files come inside a server's answer, in Base64, so the limit on an answer is also the limit on its files. Models only get text back from a tool, so the files go to the nano's computer, where it has programs for them.

Many apps, and most behind Composio, answer with a link instead. Nothing in such an answer says for sure which address is a file, and a mail can hold one from anybody. So the nano picks, with `save_linked_file`, and Nanocrew only checks that an app really sent that address. It looks in the saved steps of the chat, so that also holds after a restart, an approval or the next message. The download is Nanocrew's own request, so it works for a computer without a network, and it's anonymous, because a link may lead away from the app.

Google's server for Gmail names attachments and has no tool that returns one, so `mcp::gmail` puts one of ours among its tools. It's saved, shown and decided about like the rest, and asks Gmail's API with the connection's sign-in.

Microsoft's MCP servers only take accounts from work, and an admin has to turn on billing for them. So Outlook, its calendar and OneDrive go to Microsoft Graph, which also takes private accounts and is free, with descriptions of our own in `services/api/own`. Graph doesn't say where to sign in, so that's fixed in its `Registrar`. It also turns down the `resource` that MCP wants with a sign-in, and goes by the scopes alone. Graph hands out files in ways of its own, which `services::api::FileIn` names.

Keys and sign-ins end, often while nobody looks. `actions::expiries` looks at all of them once an hour. It asks OpenRouter and GitHub at most once a day when a key ends, tries a key whose day is over, and renews sign-ins that nobody used for three days, because many services end those that go unused. A day by itself never ends a key: it may be mistyped, and a key can be given more time. Only being turned down does. Where a provider isn't clear about why, one failure may be about what was asked, so those are counted, and only a row of them over a day ends the key. A run that began with the old key can hear that after it was replaced, so it only counts for the `version` it was about.

An address can point anywhere, also at your own network. That's why every address goes through `Address` or `services::public_web`, and why redirects are checked again.

Some sites turn programs away and have an official way in for them, so a page isn't always read from its own address (`services::site_sources`, `llms.txt`, a Markdown version). Every one of those requests goes through the same rules as the page. When the address may let someone in, none is made, because it would go to more places than its owner meant.

A PDF is read by a second process of Nanocrew itself (`services::pdf`), which has limits on time and memory and none of the server's settings. A stranger can make one that breaks what reads it, and then only that process ends. A nano gets the text and pictures of the pages (`ai::page_pictures`), because text alone loses charts and scans. What a tool returns only reaches a model as text, so the pictures go in a message of their own right after it. That message is never saved. `ChosenModel::can_see` decides whether there are any, as for pictures of the browser. If a provider turns it down, the run goes on without pictures.

A picture among a nano's own files goes the same way. `read_file` tells by how a file starts that it's one, and `actions::pictures::redraw` draws it anew, so nothing else in the file goes along, such as where a photo was taken. It's no tool of its own: a nano reads a file without knowing what's in it, and the rules for reading files hold for pictures too, also for subagents. A picture is named by what's in it, in the result and next to it, because a chart may have been drawn again under the same path. One that's in sight already isn't sent twice.

People see a PDF from a chat the same way (`opened_files::read_pdf`, `PdfPages`): as pictures of its pages, which `uploads::page` has drawn when someone scrolls to them. So the PDF itself never opens on our origin, and it works in browsers that can't show one inside a page, as on phones.

A picture on the web takes the same way to the model. `web_pages` knows it by how its file starts, and only `pictures::redraw` ever opens it, so what reaches the model is drawn anew and small. There's no text to fall back on, so the result says whether the picture follows, and a model that can't see gets an error that says so. For the same reason, a provider that fails without naming the picture gets it once more before the run goes on without. Within a run, the same picture isn't sent twice, but one that changed is.

## Chat apps, mail and notices

Telegram may send an update twice, so what it did and that it was handled are saved together. A file can take minutes to arrive, and someone who writes "stop" can't wait for that, so files come in a tick of their own.

In a group of a chat app, a nano answers whoever linked their account and addresses the bot, as if they wrote in private, but where they wrote. It's the nano's one conversation, so it knows what they told it alone. That's what makes it useful there, and also the risk: the model is told that others read along (`deliveries::AMONG_OTHERS`), which isn't a wall. What the app itself sends is one: cards, questions about approval and errors only go to the private chat.

A question with options has buttons in Telegram and Slack. It can be closed in many places, such as the app, a newer question or a message in any channel, and none of them should have to know where else it's shown. So `question_messages` says which message shows which question, and the tick that sends looks there for closed ones. Until the buttons are gone, a press on them finds the question closed and says so. The text always has the options in full, because an app cuts what doesn't fit on a button.

Slack only sends presses if its app has interactivity turned on, and the tokens we have can't find out. Without it, a button is there but pressing it never reaches us. So buttons are a setting: on for an app made from our current manifest, off for one from before. Presses come in on the same line as messages and are saved the same way, but each needs an answer within three seconds, so one from while no line is open is lost and Slack shows an error.

Slack is asked for a line that this server opens, so nobody needs a public address. An event is saved before Slack hears that it arrived. Slack doesn't promise to keep what comes while no line is open, so each time one opens, the server reads what linked people wrote since their last message.

Lark has such a line too, but only describes it through its own libraries, so `services::lark` speaks its form of it. What both share is in `services::chat_line`.

Meta calls this server for WhatsApp, and signs what it sends with the app's secret. A message is saved before Meta hears that it arrived, so Meta sends it again if that fails. People are known by Meta's ID for them, because their number can be hidden or go to someone else.

Microsoft calls this server for Teams, with a token that it signs for this one bot. The key has to be one for Teams, because others vouch for less. A chat is known by its whole address, and the bot's token only goes to Teams' own hosts. People are known by their ID in the company, and nobody from another company gets in.

For SMS, the server asks Twilio or 46elks for new messages, because Twilio only calls once and doesn't bring back what was missed. Telnyx has no list to ask for, so it calls this server at `/api/telnyx`, and signs that. What comes in is treated like a mail: it's from outside, and what it leads to is always checked.

Anyone can write a mail in someone else's name, so only its signature (DKIM) counts. Most providers sign who wrote it, to whom, about what and the text, but not how it's laid out, and they let spaces change. Someone who passes a mail on could use that to have it read in another way. So a mail only counts if every way to read it says the same. It can also come back days later with fewer lines or signatures, which is why everything that was proven of it is remembered until it's too old. One case stays open: if a copy without the line that says a program wrote it comes before the original, it looks like a person's.

What strangers send to a nano's own address goes another way, through `mail::others`. It's kept as a `KeptMail` whether or not its sender is proven, because the nano is told which. Only a proven one can start a run (`Trigger::Inbox`), and that counts as unproven like a mail does, so whatever it leads to is checked in every approval mode. Files stay in the mailbox until the nano wants them, and count only if the mail there is still the same, byte for byte.

What a nano writes to others is in `mail::writing`. The card is made from an `AskedMail`, worked out before anyone is asked: all recipients, the subject, and each file with its size and a hash. The tool gets that back from the `Gate`, reads the files again and refuses if one isn't what was shown. The limit for a day is checked before the card and once more in the transaction that saves the `SentMail`, because others may have written in between. `mail::outbox` then hands the letter over in two parts. Everything but its last line comes first, and up to there it can be tried again. Right before that line it's marked (`handed_over_at`), and a marked one is never sent again, whatever happens: if the server's answer doesn't come, its person gets a notice that it may have been sent, and the nano sees it when it looks. That's the other way round for mail to people's own linked addresses, where a second copy does less harm than none.

An answer belongs to a `SentMail` if it names its Message-ID and its sender is proven. That only tells the nano which mail of its own it's about, and the answer still counts as a stranger's.

## Meetings

A nano can't sit in a video call itself, so a service sends a bot there. `services::meetings` speaks to Vexa and Recall.ai, and both look the same from outside it: joining, waiting, listening, over.

A `Meeting` is saved before the service is asked, with a number that the service is told too. If the server stops in between, or never hears back, `meetings::follow` can still find the bot and take it out. It looks at every open meeting every ten seconds, because the services can't call a server without a public address.

When a meeting is over, what was said becomes a file and a run of its own (`Trigger::Meeting`), in one transaction with the meeting's end. Such a run counts as from outside, because anyone there could have said anything. The file is only for the run's person, so it stays on the server and never goes to the nano's computer. The nano reads it with `read_transcript`. After that, `follow` deletes at the service what it kept, and tries again until that worked.

## Phone calls

A phone company (`Carrier`) rings the number, and once someone answers it opens a WebSocket to `/api/calls/line`. Anyone can open one there, with as little room as for [strangers with a computer](#peoples-own-computers), so theirs has to name a call that's ringing, with a token that's good for one time. `services::calls::talk` then carries the sound between that line and a voice model at OpenRouter. It's one loop without a database, so it's tested with both sides made up.

What the model said counts once it was played. Until then someone may have spoken over it, and the text says so. On hold nothing is played at all.

A `PhoneCall` is saved before the phone company is asked. `LiveCalls` knows which ones this server is on, to pass on what their owner writes. `phone_calls::follow` looks after the others every five seconds: those that nobody answered, and those that a restart cut off. Like a meeting, a call that's over becomes a run of its own (`Trigger::Call`) with a file, which is kept in the same way, and counts as from outside.

`place_call`, `answer_mail` and `write_mail` have `Reach::SpeaksFor`, so its owner answers for each call and each mail, in every approval mode.

When someone calls the number, the phone company asks `/api/calls/incoming` what to do, and shows that it's really them. `actions::incoming_calls` asks for a code, and then has the same line opened, with a token that this server keeps in memory. `services::calls::incoming::patch` makes the phone look like a page to `services::voice::live`, so a call is an ordinary talk. What it leads to counts as from outside.

What differs between the phone companies is in `services::calls`: `Api` for what they're asked and told, and `Wire` for how they speak on the line. Everything else only knows `FromPhone` and `ToPhone`.

- **Twilio** gets its XML with each call. It names the call and the token on the line, and signs its requests with the auth token.
- **Telnyx** reads almost the same XML, but asks for it through an application, which has to exist before anyone can be called. It keeps the line's address as it is, so the call and the token are in there. It signs with a key of its own (Ed25519), and only its owner can look up the other half.
- **46elks** takes JSON, plays recordings (`public/phone`), and signs nothing. So the addresses it's given hold a secret that follows from the API password. It opens a line by calling a second number, and can't be told what that line is for. So `Openings` remembers which calls it was just told to connect, and `/api/calls/answered` is where it asks once someone picked up. If it can't be told which call a line is for, nobody is connected, because anyone could dial that second number, and show any number as theirs. 46elks doesn't promise that a line names the call it's for, so the numbers on it have to do. But once a line did, others of that kind have to as well, until the next restart. It doesn't say what was played, so `Clock` works that out.

Only Twilio can press keys. For the others, `tones` makes the sound of them, and nothing is taken back until they were heard, or a menu that goes on speaking would swallow them.

## Voice

- What listens is worked out for every recording: the model someone picked, or else the first of their connections that can. If their pick is gone, nothing listens, because the sound would go to someone they didn't choose.
- Each recording comes with where the person was told it goes, which also says whose key it is. If that has changed meanwhile, the server refuses it, says who would get it now, and sends nothing. The browser keeps the recording and asks.
- The framework writes an upload to a temporary file while it comes in. `dictations.rs` deletes it as soon as it has read it, before a provider gets anything. From then on the sound is only in memory. A provider's own error is never shown or logged, since it can repeat what was said. The debug log says how long listening took, and nothing else.
- One person can have two recordings written down at once, because each is in memory more than once (`Turns` in `services/voice/mod.rs`). The server limits the size to 14 MB, but doesn't measure the length: the browser stops after ten minutes. Where a provider doesn't say how long it was, Usage goes by what the browser says, up to ten minutes.
- Models make words up when they hear nothing, so the browser doesn't send silence, and an answer without a letter or a digit counts as nothing.
- A voice chat with a real-time model is a WebSocket between the page and `/nanos/{nano}/talk`, with 16-bit sound at 24,000 samples a second both ways. `services::voice::live` is one loop between that page and the model, without a database, and is tested with both sides made up. `actions::live_voice` gives the nano its work and brings back what came of it. The run gets the person's own words. What the voice model made of them only goes along as a note, because a page it was told about could have talked it into something.
- The page says how much of an answer was heard when it's cut off, so that the model knows what the person missed.
- To read an answer aloud, the browser only says which message it is. The server looks up what it says and whether this person may see it, takes the words out (`services/voice/prose.rs`) and cuts them into pieces: a short one first, so it starts soon.
- A piece is only made once the browser asks for the one before it, so stopping early costs little. Its sound goes on to the browser as it comes in. It stays in memory (`services/voice/readings.rs`), because Safari asks for the same sound several times, and each time would cost again.
- What reads is looked up again for each piece. If it's someone else by then, that piece isn't sent.
- OpenRouter only knows what a piece cost a few seconds later, so it's asked again then.
- `Permissions-Policy` keeps the microphone from shared pages and from anything a page embeds.

## Backups

A backup has to be whole or not there, and a restore has to leave the old data or the new. So both prepare everything under other names first, and one rename makes it count. What's in `.restoring` and `.unfinished-…` afterwards says how far it got.

Files in a volume can be lost without anyone deleting a nano, for example with `docker volume prune -a`. The next backups would then only have an empty folder, and the schedule would delete the good ones over time. That's why the ones from before a loss stay.

A run is saved before its file gets a name, so a crash in between doesn't lead to a second backup. Writing is synced as it goes. Otherwise every save in the app would wait for all of it at the end.

## Computers

A nano's container is the wall between what a model wrote and everything else. Files on it are in a volume, `/workspace`, so the container itself can be replaced.

The home folder of its commands is a volume too, `{name}-home`, so tools stay installed and signed in. It's not part of `/workspace`, because everyone in the space can browse and download that, and it's in backups. Tokens belong in neither.

- The token for GitHub goes with each command instead of into the home folder, so turning it off, or changing who may use it, counts from the next command on, and it isn't there for someone else's run. A program that stays in the background keeps it, because it has the same user.
- Tailscale runs beside a nano's commands as a user of its own, with its state in `{name}-tailscale`. So a nano can use the connection, but can't read its key, turn off its shields or stay in after someone disconnected it. It needs no rights of its own, because it only offers a proxy, which `ssh` finds through `tailnet.conf`. A key without a tag is refused, because that would make the nano's computer as trusted as its owner's own laptop.
- Within a run, commands over SSH to the same machine share one connection (`shared-ssh.conf`), because signing in takes several round trips each time. Each run has its own, or stopping one would cut off another. `ssh` writes over its environment there, so `KILL_RUN` finds it by the run in its socket's name. It closes after two minutes without use. A tunnel without a command never shares, because it would close with the connection.
- Without a umask of our own, everyone in a container could change each other's files.
- Switching places keeps all computers from starting. One that started meanwhile could stay on in an account nobody has a key for any more.
- After a reset, files from an old computer don't come back. Otherwise anyone could undo it.
- A nano and its subagents share one computer. What one run started is found by `NANOCREW_RUN` in its environment, so stopping that run leaves the others' commands alone. A program that clears or overwrites its environment, as some servers do, and outlives its command goes on until the computer stops. So does one that keeps replacing itself faster than it can be found. And a program that one run left there, such as a server or a queue, keeps that run's mark. What it does later for another run isn't found when that other one is stopped.
- A command that takes longer than `SANDBOX_COMMAND_TIMEOUT` goes on in the background, and how it ended is written down next to its output. Nothing about it is kept outside the computer, so `Sandbox::wait_for_command` looks again and again, and a message from the nano's person ends that wait. If the nano ends its turn instead, `actions::awaited_commands` keeps a row and looks every 20 seconds, and the nano goes on in a run with `Trigger::Command`, in the same chain. `NANOCREW_COMMAND` in its environment tells it from the run's other commands. The end of a turn doesn't end it, but Stop and a restart of Nanocrew do. One that a nano waits for also ends when its person pauses all their nanos or leaves the space.
- Of a long output, a nano gets the start and the end, with the command's exit code, because a build says what went wrong last. The first 10 MB, and the end, stay in a file in `/tmp`, for the last ten commands that needed one. It's outside `/workspace`, so it's not in backups or among the nano's files.
- Changes to files with the nano's file tools wait for each other (`Sandbox::hold_edits`), or two at once could lose one. That's one lock for the whole computer, because a file can have many paths. A command that changes a file doesn't wait for it.
- `latest` alone wouldn't bring a newer image anywhere: Docker only downloads a name it doesn't have yet. So `prepare` asks the registry about once an hour which version the name stands for, and a computer whose image is another one downloads it beside its work. After that the name means the newer image, whose ID is part of the container's settings, and it's replaced like for any other new image. What was already downloaded is what counts, so a restart or a registry that's away never moves anyone back. Old versions are deleted once nothing uses them, or a new one each week would fill the disk.
- A provider charges while a machine is awake, so looking at one never wakes it or keeps it on.
- A copy of a disk has everything that was on it. So the one that new machines on Railway start from is only made on a machine nobody used, or one nano's files and sign-ins would end up with all others.

### Files for people, and PDFs

`give_files` hands over copies of files: to a group, along with an answer to another nano, or to the person in the nano's own chat. That person sees them there in place of the call (`givenFiles`). If they wrote from a chat app, `answers::made` finds the files too, and they go there after the answer, or a link does.

With `as_pdf`, `actions::printing` makes a PDF of each file first. Nanos could always do that with commands, but each time they looked for a way, installed programs and tried again. Now it's one call that needs no yes, so it mustn't be a way around the ones that do:

- Our server makes the whole page: Markdown becomes HTML, and pictures from the workspace are redrawn and put into it. The computer only prints that, with a script of ours and a browser profile that's thrown away.
- The page starts with a `Content-Security-Policy` that allows no scripts, frames or addresses. That can't keep a page from sending the browser elsewhere with a `<meta http-equiv="refresh">`, which could print a file from outside the workspace, so that attribute is taken out.
- Office files aren't made into PDFs this way, because LibreOffice loads what they link to. A nano does that with a command, which goes by its rules.

### The browser

Its owner signs in there, and types there while they have control. If a nano's own programs could reach it, what they leave there would still be at work in that moment. So the browser runs as another user, and:

- it opens no port, because any user in the container can connect to one,
- its screen gets a random number, because a nano's programs could take the first ones and wait there,
- programs share no pictures with it in memory, because every user can read that,
- everyone else's picture ends while someone has control, because codes and messages can be read while they're typed,
- only our own pages can open the live screen, because a browser lets any site open a WebSocket.

Someone can keep logins for their nanos (`actions::keychain`). A nano that has none for a site asks with `request_login`. Its card has a form, and what's typed there goes to `POST /nanos/{nano}/logins`, never through a message, a run or the model. `keychain::give` saves it and `runs::record_answer` answers the card in one transaction, so there's never one without the other. The answer only counts for the site on the card. The run remembers which login it got (`Run::given_login`) and uses that without asking again, or its owner would say yes twice in a row. The page stays as it is while the card waits, as for a takeover, because the owner can sign in there themselves instead.

A nano names a login and the fields, and `Sandbox::sign_in` types it:

- What can go wrong is a page that gets a password meant for another, or a nano that gets to read it. So one script in the page looks at the address, the field and where the form leads, and types right then, with nothing in between.
- The field is emptied in the same command on the computer. If the server or the run stops in the middle, the password still doesn't stay there.
- The browser's errors may repeat a script, and so the password. A nano only gets our own words for them.
- A login is for one exact origin. Someone who got into an account here could otherwise point it at a site of their own, and have a nano type the password there.

Paying with a card (`actions::payments`) is built on the same parts, and differs where a card isn't like a password:

- Nothing tells which step is the payment. Some pages charge once the last digit is there, others save the card for later. So `pay` fills in the card and presses the button in one script, after one yes that covers all of it.
- That yes is for the page as it was. `OpenPage::stands_for` takes in its address, title, text, controls and when it was loaded. It's compared when the answer comes in and again in the browser, right before the first key. Once the card is typed, `type_card.js` looks whether an amount changed, and then takes the card out instead of pressing.
- A shop often has its card fields in a frame from a payment company. The shop's page chooses that frame, so its address proves little, and a stranger's page could show the same one with a purchase of its own. To tell them apart we'd have to know every company's pages and ask them. So frames are refused, and the owner pays there with `request_takeover`.
- The yes comes over a route of its own, with the security code. That code stays in memory (`SecurityCodes`), for the run it's for, and is taken out once. After a restart it's gone, so nothing is typed and the nano asks again.
- A `payments` row is saved before the first key. It says how far the payment got, and stays at `began` if the server or the computer stopped in the middle. Nothing goes on from there by itself, and the next card shows it.
- A number is often in sight, unlike a password. Its field is turned into one that hides it, everyone else's picture ends while it's typed, and a recording ends first. What the browser says afterwards goes through `services/sandbox/hiding.rs`, which takes out the numbers of cards the nano has used, also with spaces or dashes between. If the page still shows one, the browser leaves it, however the payment went.
- What a site keeps, it can charge again. So `payments::paid` has everything that uses the page ask for a while after.

A model that takes pictures can also look at the page and point at it (`ai/tools/seeing.rs`):

- Most providers take no picture in a tool's result, so each one goes in a message right after it (`ai/pictures.rs`). That message is never saved, and old pictures drop out several at a time, so a provider's cache of the conversation holds.
- A point only counts on the last picture the nano got in the same run. `services/sandbox/pointing.rs` checks the site, how far the page is scrolled and what lies at the point right before the click, because the page can change while its owner thinks about the card.
- Clicks and drags are real ones from the mouse. Scrolling is done in the page, because the browser's own wheel always turns in the top left corner.

### Videos

A nano records one of its two screens with `record_screen` (`services/sandbox/recording.rs`).

- There's one tool for both screens, and what it answers names the tools that act on the one it records. With one for each, a model has to guess which goes with what it's doing.
- ffmpeg can record a screen, but not ours: it waits forever for one that shares no memory with programs, and [ours doesn't](#the-browser). So `record.py` reads the screen and hands ffmpeg the pictures. It also leaves out pauses, and draws the pointer on the desktop.
- Each screen is recorded by its own user, in that user's home. A nano's commands can't start one, and can't reach the browser's.
- The server only remembers which run records which screen. Whoever takes control or signs in ends every recording by asking the computer itself, because one goes on when the server restarts. They also wait for one that's just starting, which goes on when its run is stopped.
- A nano's model never gets the video, so it's no content from outside.
- To edit one, a nano copies it to its files with the same tool, and shows what came of it with `show_video`. How to edit is in the image (`docker/computer/videos.md`), so it takes no room in a chat until a nano needs it, and always fits the programs that are there. It isn't a starter skill, because nobody has one of those until they add it. A test runs all its commands.
- HyperFrames comes without its own skill, which has agents send its makers notes about how they use it. The image's settings turn off its reports, its updates and the program it leaves running. It still asks Google for a font that a page doesn't name with `local`, so the guide always does.

### The desktop

A nano uses it too, with `use_desktop`, if its model can see. Here it's the other way around: whatever a nano runs can see it all. So nobody signs in there, and it's kept apart from the browser.

- Chromium hands every link and file it doesn't open itself to `xdg-open`. If that opened LibreOffice, a stranger's document would be open next to the nano's sign-ins.
- The screen has a user, a size and settings of its own. Otherwise a program on it could end it, make it huge or pass it on.
- A command only gets this screen when the nano says so (`on_desktop` in `run_command`). Otherwise a program that opens a window, or takes the mouse by mistake, would do that in front of whoever uses the desktop. Any command could find the screen by itself, so this isn't a wall, and it needs no yes of its own. A rule against the desktop counts for it too.
- With each picture, a nano gets the windows as text (`windows.py`): their titles, where they are and which has the keyboard. Programs choose what's in a title and can keep the screen from answering, so it's as much from outside as the picture, and the picture comes without it if need be.
- A subagent gets a screen of its own, because there's one pointer and one keyboard on each: two that share one would click into each other's work, and wait for whoever has control. It has a window manager and nothing else, takes about 30 MB, and up to four are open at once. It closes when the run ends, or programs nobody uses would fill the computer's memory.
- On a second screen, the text editor and LibreOffice would find the copy that runs already and open their window there. So each of these screens has its own session bus and LibreOffice profile, and every program on it a mark (`NANOCREW_SUBAGENT`) by which it's ended.
- A program can still end the connections to it, and chooses the pointer's shape and size. So the page connects again by itself, and the pointer is drawn into the picture.

### The terminal

A person's own shell on a computer, as `nano`. It says what it shows, and hears what's typed, over the input and output of a small script, as the screens do (`services/sandbox/lines.rs`). So it needs no open port and works in every place.

- Nobody has to wait for it, because a nano's own commands and those of its subagents run side by side too. So it doesn't reserve the nano, and whoever is typing doesn't stop its work.
- Its page says how much it has drawn, and the script stops reading once too much is on its way. Otherwise Ctrl+C would come after megabytes that a program had already said.
- A page can lose its connection without anyone closing it, when a laptop sleeps or a phone changes networks. The terminal goes on then, for ten minutes, and what's typed doesn't count, so it keeps a computer on no longer than before. The page comes back with the ID it made up and with how much it got and has drawn. The server still has what's between, in memory. The page asks every 20 seconds whether anyone is there, because a browser can take minutes to notice.
- Another page can't take one over: it has to be the same person, login and computer (`services::open_terminals`). What ends a terminal, such as a logout, also ends one whose page is away. A page that's closed or loaded again says so, which ends it at once.
- If the terminal ends while its page is away, the page still hears how, with the last of what it said. A sign-in often finishes while someone has another app open. Nobody can tell at once that a page is gone, so this waits until the page answers.
- When a terminal is over, the script ends every process of the shell's session. No page can come back to it, so nothing would ever end what it left there. `setsid` starts a session of its own, so that stays.
- It isn't offered where commands reach the browser: a person could then watch someone else sign in, without anything saying so.

### The coding computer

Coding agents keep their sign-in in a file that every command of the same user can read. So they don't run on nanos' computers, where a page a nano read could have it send that file away. They run on one more computer for each person, without a nano (`models::CodingComputer`), and signing in once there is enough for all nanos.

- What's different for each agent is in `actions::coding_agents`: how to get it, sign in, ask whether it's signed in, send it off and read what it said. A new one is a `CodingAgent` with its `Program` there, and its words in `lib/coding.ts`.
- Signing in is the agent's own command in a terminal, over the same script as a nano's. Anthropic lets others host its program if everyone signs in themselves with Anthropic's own flow, and this way we never touch what's secret. The others sign in with a code for another device, because this computer has no browser.
- An agent is installed there the first time, into the home folder, and not in our image. Nobody who doesn't want one has to download it.
- `CodingComputer::agents` has those that said they're signed in when a terminal closed. Asking each time the page opens would keep the computer on.
- Vibe has no command for that. Asked with no tokens to spend, it stops at that limit without asking a model, and only gets there with a key.
- A check that takes longer than 30 seconds says nothing, since the computer may only be busy. The page then keeps what it knew, and a turn starts anyway.

Someone's nano sets up code workplaces too (`workplaces::set_up`), because talking to it is easier than a form. A workplace says whether its nanos ask before each task, so a nano that could change one alone could also stop itself from being asked. That's why each change is a card, in every mode and whatever the rules say (`Reach::SetsUp`). The card also names what the nano left out, such as that all nanos may use it.

The list of repositories comes from GitHub with the token of a connection (`github_access::repositories`), and only when someone opens the picker. A sign-in through Composio has no token that we or an agent could use, so it isn't in there.

A nano never gets a command there. It picks a code workplace by its name and writes a task, and `actions::coding_sessions` puts both into a fixed script as arguments. So what it can reach is what the agent does with the task.

- The work goes on after the nano's turn, like a command it waits for: it's saved in `coding_sessions`, the `follow-coding` tick looks for its end, and a `Trigger::Command` run tells the nano in the same chain. That's why it's only for a nano's own chat. Elsewhere someone expects the answer from the turn itself.
- The script prints the session's ID and one word for how it went before anything the agent said. Only the first line like that counts, because the rest can be anyone's.
- What an agent does meanwhile is in the file it prints to. `coding_steps::follow` reads what's new there every five seconds, from the line that `CodingSession::steps_read` says, so neither a restart nor a second look loses or repeats a step. Each agent's `steps` in `actions::coding_agents` is a jq program that turns its lines into ours, on the coding computer, so results of its tools never leave it. `can` says what an agent can do, and the page offers nothing else.
- `CodingSession::ended` says how a turn went as soon as that's seen, for the line in the chat. `command` stays until its nano was told, which may be later because the nano is busy. What it's told is saved at the same time (`outcome`), because the computer may be off or say something else by then.
- `coding_sessions::stop_one` ends one agent by its `mark`, and wakes nobody. The session is `quiet` then, and `coding_steps::include` tells the nano with its next step. The nano would otherwise wait for a message that never comes.
- Without room for another agent, a session waits in line: `waiting` has what it's to do, and `command` is empty as for one that's about to begin. So Stop, a pause, a nano that goes and a goal that asks whether something is still at work all treat it as work, without knowing of the line. `start_next` runs last in the `follow-coding` tick, after the ends were seen, and ticks never overlap. It clears `waiting` in the transaction that finds room, before anything goes to the computer. If the server goes away right then, the next look finds a session that never began, and tells the nano instead of starting it again.
- `waiting` stays on a session that was stopped before its turn. That's how the nano learns that nothing was done, and that an agent can't go on with something it never heard of.
- What's in the way of a pull request shows long after the agent is done. `pull_requests::follow` saves how it stands, and where the workplace wants it, the `follow-coding` tick (`look_at_pull`) wakes the nano with another `Trigger::Command` run. That only reads the database, so a nano that's busy or at its limit hears it later without another question to GitHub. The run counts as from outside, and the nano only gets our own words, the link and the IDs of reviews: what failed or what a reviewer wrote can be anyone's text, so the agent reads it on its own computer.
- GitHub works out conflicts anew after each push, and says nothing until then. So `conflict_head` and `ready_head` name the commit they're about, and anything about an older one doesn't count. The same goes for a new commit in the branch it goes into, so one that a nano follows is looked at again two minutes later. `ready_head` goes by GitHub's own `mergeable_state`, which knows what a repository asks for, and by the reviews, because without such rules GitHub lets one be merged that someone asked to change. GitHub Actions also takes a moment to begin, so one without any checks is only ready after ten minutes.
- A session keeps the IDs of all reviews its nano heard of (`heard_reviews`), not only the highest. GitHub gives a review its ID when someone begins to write it, so one with a lower ID can come later.
- Every session has a git worktree and a branch, over one copy of the repository. A lock lets only one of them get or update that copy at a time.
- Agents do everything without asking, because nobody can answer them. The computer of their own is what holds them. MCP servers and the apps of the account are off, or a nano could reach them through an agent without any of our rules.
- Codex names its sessions itself. The script keeps that name beside the result, and the rest of Nanocrew only knows ours. If Codex was stopped before it said one, that session can't go on, or it would start over without the task.
- OpenCode isn't one of them. It has free models that need no account, and could send someone's code to one they never picked.
- Claude Code's cloud sessions can't be started from a script yet, only from its own screen. So all work is on this computer.

### People's own computers

A nano can run commands on a computer of its owner's own. `nanocrew-link`, in `link/`, runs there as that person. It's a package of its own, so the server's tests don't build it, and it shares one file with the server: `link/src/protocol.rs`. The [design](own-computers-design.md) says why it's made like this, and what may come next.

- The computer opens a WebSocket to `/api/own-computers/line`, because most can't be reached from outside. Anyone can open one, so `own_computers::carry` says nothing before the other side has shown a code or that it knows our key, and does nothing before it has shown its own.
- Until then it counts as a stranger (`services::strangers`). There's only room for so many, and for fewer from one address, as far as [`TRUSTED_PROXIES`](server.md#your-own-proxy) lets us know it. When it's full, whoever waited longest has to go, so nobody keeps others out by opening lines and saying nothing. Computers that are connected have room of their own, so strangers can't take it.
- What goes over it is encrypted by Noise, from the `snow` crate. A code is an ID and a secret. Both sides mix the secret into the first meeting (`XXpsk0`), so a wrong one ends it, and each learns the other's key there. Later they meet with those keys (`IK`).
- A command is an `OwnCommand`, with a number that's saved here before it's sent, and there before it starts. It's sent once. After a break the server only asks what became of a number (`left_open`), and a number that was answered never starts later. If nobody knows how one ended, the nano hears exactly that.
- `services::own_computers::Lines` has the open lines in memory. That works because only one server uses a database.
- Stop is saved in the transaction that ends the work (`stopping`), and sent after it. If the computer is off, that's the first thing it hears when it's back. By then it has ended everything itself, because it does so after two minutes alone.
- Waiting for a command is the tool's own work, so nothing wakes a nano later. A command that goes on after its turn is seen with `check_on_computer`.
- Whether it asks is up to the computer (`OwnComputer::asks`), and work that came from outside always asks (`own_commands::came_from_outside`). It isn't enough that outside content is in sight: that would be almost always, since what a computer prints is outside content too.
- A yes is for the computer that was on the card, by its key (`AskedComputer`). `run_on_computer` compares it once more right before it sends.

## Pull requests

Work on code ends in a pull request, or its owner never sees it. So every nano is told to open one and show it with `show_pull_request`, and a coding agent to push its branch and open one (`ABOUT` in `actions::coding_sessions`). Models forget, so `actions::pull_requests` also looks by itself: `made_in` asks GitHub for one from the branch of a session that ended, and `notice` reads the result of a command or a connected tool that opens or pushes. For a command in the background, that's the result that says how it ended (`notice_later` when the nano is woken for it). A link that's only mentioned gets no card.

A card is a `PullRequest`, one for each person, nano and address. It moves to where it was shown last.

- **How it stands** is asked at GitHub and saved: the title, stage, checks, review and how much changed. The `follow-pull-requests` tick asks again, often while something happens there and less and less after that. It stops once one is merged, after two weeks for a closed one, which can be opened again, and after half a year without any change. When GitHub says that a token asked too much, only what needs that token waits.
- **With whose token:** those of the run's person that this nano may use (`github_access::readers`), one after the other, and last without any, as for everyone. So a card is only for that person, also in a group. Without a token we only ask for the pull request itself, because GitHub answers just 60 such requests an hour.
- **In Telegram, other chat apps and mail** there's no card, so the answer brings the link (`Made::pulls`). One that a subagent opened comes with the nano's answer to its report.
- **On other sites,** such as GitLab, a card only has the link. Asking there would mean a sign-in for each service.
- **The title is a stranger's words.** The page shows it, and the model only hears our own words for how it stands.

The changed lines can be a lot, and are someone's code. So they're never saved, cached or logged, and take this way only:

1. Opening the panel (`?pull=`) asks for the optional prop `changes`. No other visit and no live update does.
2. `pull_requests::changes` first asks how much there is. More than 300 files or 20,000 lines aren't loaded at all, and the panel links to GitHub.
3. Of what's loaded, `within_limits` keeps up to 400 lines for each file and 2,000 together. The rest is a link for each file.
4. `useChanges` takes them out of the page's props and the browser's history as soon as they're there. Only the open panel holds them, and closing it lets go of them.

## What leaves an install about itself

[What Nanocrew reports](telemetry.md) says what goes out. Three parts do it, and none of them can hold up or fail anything else.

`actions::telemetry` makes the usage report from the database when it's due. The page in Settings gets it from the same function, so what people see is what's sent. It counts whole days that begin after the notice was shown, so nothing from before is ever in it.

`services::error_reports` hears of every error. An error of a library can quote what it was given, like the start of an answer that isn't JSON, so the message only goes to Sentry when its type is one of ours. A model that doesn't answer, an empty account or a refused key is nothing to fix in the code, so `RunFailure::is_to_be_expected` keeps those out of Sentry. They're still in the log and in the counts. Sentry only hears when a provider turned down what we sent, and of errors nobody recognised.

`services::ai_traces` hangs on `Meter`, which every request to a model passes anyway. We don't use the traces of the framework: they'd have each query and each address, also those of shared pages, and add a header to requests that go to strangers' servers.

## The frontend

Many people open Nanocrew on a plain `http` address at home. Browsers have no clipboard, no `crypto.subtle` and no `randomUUID` there. It's also why going back after someone else logged in is kept apart twice: by `encrypt_history` where the browser can encrypt, and by `lib/goingBack.ts` everywhere else.

A long chat has a lot on it, and some people open it on an old phone. These keep that quick:

- React Compiler, set up in `vite.config.ts`, has a component drawn again only when something it uses changed. It leaves out what it can't work with, such as a function that calls itself in a component, and React Doctor reports those. Something new made with every key, like the form from `useMessage`, still draws all that uses it, so give a list only what it needs.
- Browsers ask a server without HTTPS for six files at a time, and the build's own way to share code made over 160 small ones for a chat. So `vite.config.ts` puts them into a few: the libraries, what every page has, what logging in takes, what the layouts take, and what some pages share. Logging in never loads the layouts. The code of the main places, and of the panels beside a chat, loads after the first page, while nobody types (`lib/warm.ts`), so a first visit only waits for the server.
- `app.html` has the outline of the app in it, so there's something to see before the scripts are in. `useAppScreen` takes it away in the same paint that the app appears in.
- A reply that's being written is cut into pieces that can each be read by themselves (`piecesOf`), and only the last one is read again with more words. A test holds the cut text against the whole, at every length.
- A nano's colour is in variables that all inside inherits. Round the whole app, it had every element of a long chat styled again at the press that leaves it, before anything showed. So the page that's there keeps its colour until the next one takes its place.
- The feed's connection is in a `SharedWorker` that all tabs join (`lib/feed-line.ts`), because browsers only make about six connections to a server without HTTP/2. Whoever joins one that's already open is told `connected`, so it reads everything again as after connecting itself. Browsers without shared workers, such as Chrome on Android, connect in each tab.
- A draft has all of a step so far, and comes up to 16 times a second. So each connection to the feed gets it in full once, and then only what came to it (`Additions` in `services::feed`). `lib/whole-drafts.ts` puts them together in the worker, because a tab that joins later needs all of it. A page from before an update doesn't ask for that, and gets whole ones.
- Most of a long chat is the same each time it's read again. So the page names the parts it has in a header, and `leave_out_known_parts` leaves those out of the answer. The names are keyed hashes of each part's text, with another key in each process. Otherwise someone could write two commands with the same name, and a card would show the one from before. After a restart no name fits, and the page gets everything once.
- Drafts come more often than a slow device can draw them. `lib/feed.ts` shows the newest once per frame, or they would pile up and freeze the page. Where drawing one takes long, it then leaves the page alone for twice that time, and waits up to two seconds for someone to stop typing.
- Extensions such as ad blockers look through the page each time something in it changes, and on a slow browser that takes longer than the time to the next letter, so letters pile up. So plain typing changes nothing but the box: `changeQuietly` in `lib/drafts.ts` puts a letter in the draft at once, and the page only hears of it, and it's kept for a reload, when they pause. An empty box, `/` and `@` change what's around it, so those are told at once (`isPlainTyping`). React doesn't hold the box's words, because it would write them into the page again with every letter. `fillBox` puts them in when they come from somewhere else.
- What the feed says to read again waits until someone hasn't typed for 0.8 seconds, but no longer than four (`createReloader`). With nanos at work that's several times a second, and each answer draws part of the page. A shorter pause ends between two words, so the answer came right when they went on.
- After each answer, Inertia saves the whole page in the browser's history, for going back to it: it copies it, encrypts it and hands it over. A long chat has megabytes of what tools gave back, and nobody saw a letter they typed meanwhile. So what the feed reads again isn't saved (`reloadUnsaved` in `lib/unsaved.ts`), and the page is saved once as someone leaves it.
- The live screen beside a chat is drawn by the same thread as the letters. A page that moves in a nano's browser changes it over a thousand times a second, also while no nano works. So for whoever only watches, `givePageTime` in `lib/screen.ts` hands that on a bit per frame and holds it back while they type. The screen sends less by itself when it hears back later.
- HTML beside a chat has an origin of its own, but not every browser gives it a thread of its own: Firefox doesn't. So the frame (`page_frames`) has its own `requestAnimationFrame`. Where a frame takes over 25 ms, an animation leaves as much again free, unless someone is busy in it, and holds still while they type beside it. The free part is needed: Chromium can otherwise put drawing before the message that says they type. What CSS moves holds still too while someone types, if drawing it takes that long. What goes by a timer isn't held.
- Nothing is worked out from what a tool gave back more than once (`isPlain` in `lib/activity.ts`), because each frame of a reply goes through all lines of the chat. And browsers ask another process for `Notification.permission` and hold up the page until it answers, so `lib/push.ts` remembers it.
- A chat opens with its latest lines, and `lib/gradually.ts` adds the older ones ten at a time, once the page has a moment and nobody has typed for half a second. Each time is for good, and what someone reads stays in its place. Going to a message that isn't there yet draws the rest at once. It was one deferred piece of work before, which React began anew with every word of a reply, so with a nano at work it took over ten seconds and held up typing on slow devices.
- A browser skips the words of a nano's messages that are far from the screen (`chat.css`). That cuts off what sticks out, so it's only for the words, never for a whole message with its buttons. And no rule for the lines of a chat ends in `+ *`: when a line comes or goes, a browser would style everything in the lines after it again, which took longer than all else together.
- Not every proxy in front of Nanocrew compresses, so `http/middleware/compression.rs` does. It names the types it's for, because the feed must go out at once, and pictures, sound and backups are packed already. A page is packed again for each answer, and a long chat with much in it took longer for that than for everything else, so it packs at a level that's quick rather than small. It does that once the page is made, not as a layer round it, because Brotli's state would sit on the 2 MB stack under everything that makes the page.
- A nano has thousands of runs after a while, and the feed has every open page read again after each step. So what's read for every chat or page has an index, such as `latest_runs` and `waiting_runs`. Those are for one query each: SQLite only uses them when it finds their conditions in its text, word for word. `tests/approval_queue.rs` fails when one of them isn't used anymore.
