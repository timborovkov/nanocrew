---
paths:
    - 'src/actions/{chat_apps,telegram,messaging,mail}/**'
    - 'src/actions/{notices,push,meetings,phone_calls,incoming_calls,call_settings}.rs'
    - 'src/services/{telegram,slack,whatsapp,teams,lark,mail,calls,meetings}/**'
    - 'src/services/{chat_apps,chat_line,chat_text,elks,telnyx,twilio,push,watchers}.rs'
    - 'src/models/{chat_app,telegram,mail,message_request,phone_call,meeting,push_subscription}.rs'
    - 'src/http/handlers/{chat_a*,telegram*,mail*,waiting_mails,whatsapp,teams,telnyx,notifications,push_subscriptions}.rs'
---

# Chat apps, mail and notices

- Everything from Telegram goes through `actions::telegram::inbox`. The transaction that acts on an update also marks it as handled, and `telegram::accounts` alone decides who a sender is.
- Files are fetched in a tick of their own, so `is_urgent` updates, a stop or an answer to a card, never wait for one.
- Messages leave through `telegram::replies`, which queues them, never straight through `Api`. An address of Telegram's API holds the bot's token, so it's never logged.
- Only a whole message counts as one of Telegram's commands. Any other `/name` is a message, so it picks a skill as in the app.
- A forwarded message is a stranger's words: its run is `outside` and `forwarded`, so ask `Run::is_owners_words`, not only for the trigger. It never picks a skill. A file someone sends without forwarding it counts as their own, as in the app.
- A Telegram card shows all of a call, with hidden characters spelled out, or it has no buttons. Pressing one goes through `runs::record_answer`, like an answer in the app. Work goes on while a card waits, so a message that joined a run goes with that run (`Run::joined`), not with whichever ends next.
- What's only true for one phone company belongs in `services::calls` or its own service (`Carrier`), and what people read names the one they picked. What it sends counts only after `Api::sent` or `Keys::signed` says it's from there. An address given to 46elks holds a secret, so it's never logged.
- Slack, WhatsApp, Teams, Lark, SMS and any app like them go through `actions::chat_apps` with tables that say which one a row is about (`ChatKind`). What's only true for one of them belongs in its service. Only `ChatAccount` decides who a sender is, and only with the workspace that's set up.
- A chat app may load a picture as soon as a message arrives, and its address can carry anything out. So where an app shows pictures from Markdown, they become links (`teams::written`).
- In a group or a channel, only a message that's meant for the bot counts. Nothing else said there is saved, not even for a moment: Telegram's `keep` writes down only the update's number. A service's `incoming` decides that, and sets `Incoming::among_others`.
- What's answered there goes to `MessageRequest::reply_to`. Everyone in the group reads it, so what a run asks, cards and why it failed only go to the private chat, and the group gets a line without details. A command that's for one person (`ONLY_ALONE`) does nothing there. A message from a group never changes `ChatAccount::chat`, where news go.
- What someone else wrote in a group and a message answers is `runs.quoted`, a stranger's words that make the run `outside`.
- Nothing is approved there: whoever wrote gets a link to the app, and a word like "yes" is a message.
- What Telegram and the other chat apps do alike is only once in `actions::messaging`: `incoming` marks a message as handled, tries it again and limits guessing, `outgoing` says when something goes out, and `codes` makes the codes that link an account. Change it there, never in one of them.
- What people get outside the app has shared parts in `actions::messaging`, and each channel only draws and sends it. A message that waits for its answer there is a `MessageRequest`, saved with its run, with the link of the one channel it came from.
- `answers` decides which of them a run answers and what's new since the last time. It returns something once, so queue that in the same transaction. One run can answer messages from several channels, so `notices` gives all of them their turn before it returns. `asked` puts into words what a run asks.
- A file a nano gave in its own chat goes to the chat app as a message of its own, after the words: a row with `shared_file_id`, sent in a tick of its own so other chats don't wait. Its words are a link to it, which people get if the app doesn't take it (`ChatKind::takes_files`, or refused). A refused file never pauses an app or notes a problem. WhatsApp can refuse one after it took it, so `outbox::link_instead` still has the link then.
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
