---
paths:
    - 'src/services/approvals.rs'
    - 'src/actions/{approvals,approval_queue,edited_calls,waiting,questions}.rs'
    - 'src/ai/{checker,reviewer}.rs'
    - 'src/ai/tools/**'
    - 'src/models/{approval_rule,question}.rs'
    - 'src/http/handlers/{answers,approval*}.rs'
    - 'resources/js/components/approvals/**'
    - 'resources/js/lib/{approvals,approval-queue,questions,edits}.ts'
---

# Approvals, cards and questions

## Approvals

- `Standing::decide` in `services/approvals.rs` is the one place that says whether a call runs, waits or is refused.
- Whatever fails or isn't clear goes to the owner.
- Files for a group in a chat app wait for the owner, in every mode, once anything from outside is in sight (`Standing::may_hand_out`). People there can't use the nano, and one of them may have asked for the file.
- What a nano changes in an artifact that guests have, or answers to a comment there, is in front of strangers at once. So with anything from outside in sight, that's `Reach::Keeps` and not `Looks` (`Standing::tells_guests`). A new tool that puts something there goes in that list, and its `agent.check` gets the artifact's number.
- An approval counts once, for the exact calls the owner saw. It's cleared before the command runs.
- Someone can change a text on their card before they say yes, but only what `Declared::editable` names for that tool, never what decides where it goes. `runs::record_filled` checks that and keeps the change with the card, for that one answer (`actions::edited_calls`). It never comes with a rule or a yes to more.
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

## Cards that wait

- A message is never an answer to a card, whatever it says.
- A nano can have several `waiting` runs, and still works on one run at a time. So `waiting` says nothing about whether it's busy, and nothing may expect a single card. They can be in different chats: `waiting::open` has all of them, and `waiting::open_here` those of the chat the nano is loaded for. The very same call waiting in another chat is a card of its own there.
- A card is one run and its `waits_in`, the saved message its calls are in, which stays the same for as long as it waits. Providers reuse the IDs of calls, so always name a card by that message and all the calls it shows. Answer it with `runs::answer`, and end one nobody will answer with `waiting::close`.
- A routine's card expires by queueing its run with a no, and keeps its `waits_in`, so the step still moves and is refused.
- Read cards from `chats::load`, or `chats::cards` for a nano in a group. `approval_queue::load` has those of one person from all chats, for the page with everything that waits (`/approvals`). It only gathers what's theirs to answer, and nothing there answers several at once.
- Tell someone about a card with `messaging::approval_path` or `approval_address`, never the chat's address. While that page is open in front of them, nothing else tells them.
- An answered step moves to the end of the conversation, in the transaction that uses up the answer. So what it returns counts as outside content from there, and a crash either keeps the answer or loses it, but never uses it twice.
- Work goes on while a card waits, so what a nano did for others can come in the middle of someone's paused run. `history::start_of` begins after the last of that, because the run's own part is sent as it was saved. Someone else's card only says who it waits for (`Card::person`).

## What a server asks

- A connected server can ask something before it goes on with a call (`services::mcp::forms`). It's a card like any other, and the call goes out again, unchanged, with what its owner answered. That answer is for this one call, and it's gone once the call used it (`Gate::reply_to`).
- Such a card only takes an answer to each field, checked against what was asked (`Inquiry::answer`). All of it may be empty, if nothing is required, but the answer has to come from that card. A plain yes, one for the whole request, a rule or a click in a chat app never counts for it, and no model answers it in any mode.
- The words are a stranger's. Show them as the server's, with hidden characters spelled out. `Inquiry::state` is only for the server, and never gets to a page.
- A question that has something typed into it and speaks of a password, a key or a code is refused, and so is one that isn't a form or is too long to be read.
- The call has already run by then, so the run stops before its next step (`Gate::has_to_pause`), and `waiting::reopen` opens the call again. That gives the step a new ID, so an answer to an earlier card never counts for it.

## Questions with options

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
- Outside the app a question is text (`questions::in_words`). In someone's own chat with the bot in Telegram or Slack it has a button for each option too (`telegram::questions`, `chat_apps::questions`). A press is a click: it saves with `questions::record_answer`, in the transaction that marks the update or message as handled (`messaging::buttons`), and never approves a call. In a group of a chat app it stays text, because anyone there could press.
- A `QuestionMessage` is a message outside the app that shows a question with buttons, whichever app that is. Nothing that closes a question has to know about those: the app's own tick looks for closed ones and takes their buttons off (`close_settled`).
