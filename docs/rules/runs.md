---
paths:
    - 'src/actions/{runs,side_chats,kit,begun,history,transcripts,tries,waiting,message_queue,chats,chat_search,group_chats,groups,people,nano_choices,heard,search}.rs'
    - 'src/services/{runner,feed}.rs'
    - 'src/models/{run,room,side_chat,person,nano,nano_choice,group,queued_message}.rs'
    - 'src/ai/{nano_agent,room,summary,thinking,results,repeats,abilities}.rs'
---

# Runs, and whose work they are

## Whose work it is

- What someone sets for one nano, its mode, its model and what they hear about it, is in `nano_choices` and only counts for them.
- A `Pin` is only for whoever set it. It keeps a nano, a group or an artifact on top of one person's sidebar.
- So is a `ChatRead`: until when someone has read a chat. Only a page that's in front of them moves it: an open `/watch` tells it of news, and it answers (`chat_reads::read`). The connection alone says nothing, because one that broke off can look open for minutes. What a run leaves without words, a failure for example, is in `runs.news_at`. What a nano says while it's still at it isn't unread yet, and neither is what it does when it looks back.
- What was asked in a group of a chat app (`runs.among_others`) never joins a run, and nothing joins it. Or others would read the answer to private work. `runs::add` passes it on to what the nano goes on with in that chain, and such a run leaves private messages that weren't read yet to the next private one.
- A message never joins a run for someone else. If it was held, only its writer's next run reads it.
- A run with a `guest_id` is for whoever pays for that guest, and only the guest and that person see any of it. It's in no chat, history, search or unread mark of the nano, and never joins another run. A new query over `runs` or messages that means the nano's own work has to leave it out.
- Work keeps its person through every nano it's handed to: `delegation` saves them with the `Exchange`, and all runs of one `chain` are for them.
- Only a run's own person is its owner. `actions::people` says who wrote what. Whatever anyone else in the space wrote, in the chat, a memory, a routine or the nano's description, is marked for the model and counts as outside content.
- A file has no such mark. So once a nano's space has had a second person (`Standing::others`), connected tools ask in every mode, unless the tool's own rule is "Always allow".
- Nothing runs for someone who isn't in the space any more: `Gate` checks before every step and tool.
- What a page shows of a chat depends on who looks. What a run asked, why it failed, what its connected tools did, and what its skills say (`ai::skills::without`) are only for its person, also in drafts (`Draft::seen_by`). The model gets the same when it works for someone else (`transcripts::is_public`, `actions::history`).
- What was said in a meeting or on a phone call (`Trigger::is_private`) is only for the run's person. Others, and their models, only get that it's over. Its file never goes to the nano's computer, where everyone can look, and `uploads::seen_by` says who may open it. The nano reads it with `read_transcript` (`actions::heard`).
- What a nano writes itself is for everyone in the space, and the pages for connections and invites say so. So is what it writes to another nano, in a group or as a subagent, which keeps its outside mark.
- Everything else about a run in a group or for another nano is only for its person, as in a nano's own chat: `group_chats::load`, `Teamwork::load` and `subagents::open` take whoever is looking.
- Someone who leaves, or a nano that's set aside, ends its work with `delegation::end_all`, which also closes what it asked others for. Do what it returns (`Aftermath`) once the transaction is saved.

## Runs

- Anything that must not overlap with a nano's work, like deleting it, holds `Runner::reserve` while it happens. That's only possible while none of its lanes is at work, and keeps all of them. What only needs its computer holds `Runner::reserve_computer`, which goes by everything but work for guests. What only needs the nano itself, like its owner using its browser, holds `Runner::reserve_nano`.
- A nano has several chats of its own: its main one and each `SideChat`. Say which one you mean with a `Room`, and never take "in no group" for "in the main chat". `Room::is_nanos` means all of them, `Room::MAIN` only the main one. In tables that have no `Room`, such as `queued_messages`, look at `side_chat_id` and `group_id`.
- A run in a chat isn't always the nano's own: a subagent has the `Room` it was started in. So compare `Run::conversation`, or check `subagent_id` too.
- Ask what goes on in a chat with that chat's `Room`, also to stop or delete it. Work in one never ends, answers or joins what's in another.
- How a subagent's run ends is never sent as the nano's answer.
- End a run with `finish` in `actions::runs`, so messages it never replied to are released.
- When someone says stop, call `runs::stop`, not `Runner::stop`, which only ends the one run it's given. In a group, call `runs::stop_group`.
- Both also stop every message that person sent before in that chat, and everything in its chain, wherever that runs. What the nano itself does in that chat ends whoever it is for, with its whole chain, and so do the subagents that work there for that person. Other people's cards and messages, and runs with other triggers, stay as they are.
- A message whose run ended before the nano read it stays in the chat, whether the run was stopped, archived or failed. The nano reads it when the owner writes again.
- A message only for people (`GroupMessage::for_people`) makes no run, and no nano takes it for something it was asked. Whatever shows a nano such a message says what it was. It never names a nano, answers a question or waits in a queue.
- A message someone queued is a `QueuedMessage` and no run, so nothing that looks at work counts it. Only `message_queue::take` turns one into a run, in the transaction that deletes it. The runner calls `message_queue::go_on` before it looks for its next run. What else ends work that a queue waits for calls `advance`.
- Work that's stopped, or didn't end well, pauses the queue of whoever it was for, in the same transaction. Only they can let it go on.
- A call without a result makes a provider refuse the whole chat, so none goes to the model without one. `waiting::make_way` settles a step that was cut off before anything comes after it, and `history::complete` repairs what's sent, for chats that are broken already.
- A model can garble the arguments of a call, and the framework then saves them as plain text. So never index them with `[…]` to change them, which panics. `transcripts::only_fields` takes the text out for the page and for the model, because providers refuse it.
- No tool may run before its step is saved (`begun::save_before_tools`), or a nano would do it again after a crash. The framework only saves a step once its tools are done.
- What a model can read comes from `ChosenModel::limits`, and what a request takes from `ai::room`, never from a fixed number of characters. The latest messages may only be shortened by `Summarizer`, never dropped.
- What a nano works with in a run, such as who it can ask and what its person set up for it, is looked up once, in `Kit::for_run`. Something new of that kind gets a field there, or in `ai::Abilities` if its person sets it up, and nothing looks it up again between steps.
- A run asks a model again only through `actions::tries`, which goes on from what's saved. Give a new failure its `Remedy`, and only `TryAgain` if the same request may well work in a moment. A pause, a limit or a refused request never is. A model that doesn't answer is no error of ours: every such failure is a `RunFailure`, which Sentry doesn't get unless we may have caused it (`RunFailure::is_to_be_expected`).
- A backup model is only ever one that the run's person picked, because its provider reads their work and costs them money. When a run switches, everything that goes by the model switches with it (`With`, `Summarizer::go_on_with`).
- `read_result` only has what the same run was shown before, so it needs no other check. Never save that anywhere.
- `actions::search` is for people, over all chats they may open. Its index (`chat_words` and `group_words`) only names messages that may have the words. Each is then put together as its chat shows it to that person (`Transcript::said`), and only what's in that counts. So whatever a chat hides is hidden there without another rule. Never answer from the index alone, also not how many there are.
- What's in the index is in the views `chat_texts` and `group_texts`, and triggers keep it right. A new way for people or nanos to say something in a chat (`Trigger`) goes into the view, with a migration that fills the index again, and into `search::in_entry`.
- `search_chat` and `read_chat` only look in the chat the nano is loaded for, and find what people and nanos wrote, never what tools returned. Each message brings back what was in sight when it was written (`Found::sight`).
- Claude's thinking only goes back while everything before it is exactly what it was, or Anthropic refuses the request. `Thinking::keep_valid` in `ai/thinking.rs` sees to that, at the end of `NanoAgent::prepare_step`. Whatever changes a step's instructions, tools or messages goes before it. Only marks for caching go after.
- Whatever changes who is in a space calls `Feed::moved`, so open pages stop hearing about it.
