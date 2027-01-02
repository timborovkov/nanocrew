# What's new

Each release has a heading with its version, and what's below it goes into the release on GitHub. [Update Nanocrew](docs/updates.md) says how to get one.

## Unreleased

New:

- **Search all your chats at once.** Press Ctrl+K, or ⌘K on a Mac, or the button above the list, and type what you remember. It looks through every chat with a nano and every group you can open, in all your spaces, and opens the chat at that message. [How it works](https://github.com/timborovkov/nanocrew/blob/main/docs/using.md#find-what-was-said)
- **Use an artifact like an app.** Pin one to your list of chats, for you alone, and it opens over the whole screen without the chat. Its menu also puts it on your phone's home screen or your computer, with its own name and icon, and guests can do the same with what you share with them. Chrome and Edge don't install it beside Nanocrew if that's installed already, and [the guide says what works then](https://github.com/timborovkov/nanocrew/blob/main/docs/phone.md#an-artifact-as-an-app-of-its-own). A pin used to be for the whole space: [what becomes of those](https://github.com/timborovkov/nanocrew/blob/main/docs/updates.md#pinned-artifacts).
- **Share an artifact with people outside your space.** Press **Share** and invite them with a link. They join with just a name, without an account, and see only that artifact. They can look, comment, or use an HTML artifact together with you, such as a poll or a checklist, and everyone sees each change at once. Someone you trust can manage it for you: they invite others and decide what guests may do. You see who joined, and removing someone works at once, also while they have it open. Public links stay as they were. [What guests can see](https://github.com/timborovkov/nanocrew/blob/main/docs/sharing.md#guests)
- **Guests can write to the nano.** Those you let use an artifact can ask the nano that made it, and those who can edit can have it changed and go back to older versions. The nano answers with your model and at your cost, up to 30 messages a day for each guest, which you can change or turn off under **Share**. It gets nothing there but that artifact: no memory, files, mail or saved logins. Only you and the guest read what they write. [Who pays and what guests can do](https://github.com/timborovkov/nanocrew/blob/main/docs/sharing.md#when-guests-write-to-the-nano)
- **Let nanos work on each other's artifacts.** Under **Share**, say which other nanos may use or change something that one of them made. Until you do, they can only look at it. [What each may do](https://github.com/timborovkov/nanocrew/blob/main/docs/sharing.md#other-nanos)
- **Know when a key ends.** Settings shows when your keys for OpenRouter and GitHub end, and you can enter the day for others. You're reminded a week before. When a provider stops taking a key, your nanos no longer try it, you're told once, also when a key only keeps failing, and your backup model takes over if you picked one. Sign-ins that nobody uses for a while are renewed by themselves. [How it works](https://github.com/timborovkov/nanocrew/blob/main/docs/models.md#when-a-key-ends)
- **Routines check first.** Give a routine a command that looks whether there's anything to do, or ask your nano to write one. If it finds nothing, the run is skipped and your model isn't asked, so looking every ten minutes costs nothing. The run history shows what was skipped, and you hear about it if the command breaks. [How to check first](https://github.com/timborovkov/nanocrew/blob/main/docs/routines.md#check-first)
- **Be told once.** Ask a nano “tell me when the deploy is done, at the latest by six”. It looks until then, tells you once it has happened, and tells you if it hasn't. [How waiting works](https://github.com/timborovkov/nanocrew/blob/main/docs/routines.md#wait-for-something-once)
- **Nanos can write to people first, by email.** Ask one to get an offer from a shop or to write to a customer, with files from its computer. You see who gets it, the text and the files, and say yes to each mail. If one doesn't get out, you're told. Answers come back to the nano in the same thread. Whoever set up the mailbox turns it on in Settings, under Messaging, and chooses how many people a day. Answers to mail can have files and Cc now too. [How it works](https://github.com/timborovkov/nanocrew/blob/main/docs/mail.md#let-nanos-write-first)
- **More from GitHub starts a routine.** Finished workflows, reviews and comments, besides pushes, issues and pull requests. If you added a webhook on GitHub before, [tick the new events there too](https://github.com/timborovkov/nanocrew/blob/main/docs/updates.md#from-033-to-the-next-one).
- **Spreadsheets.** Ask a nano for a spreadsheet and it opens right beside the chat, without Google Sheets or another app. It has formulas and several sheets. You can change cells yourself, and download it as an Excel file. [How it works](https://github.com/timborovkov/nanocrew/blob/main/docs/using.md#artifacts)
- **Comment on what your nanos make.** Select words in a document, a page, code or HTML, pick a cell of a spreadsheet, or click a spot in a drawing, and say what should change. Press **Send to** your nano, and it makes the changes and answers each comment. Everyone in the space can join in, and so can guests. Nobody with only a public link sees any of it. [How it works](https://github.com/timborovkov/nanocrew/blob/main/docs/using.md#comment-on-an-artifact)
- **Comment on changed lines of a pull request.** Open **See changes**, pick lines in as many files as you like and say what should be different. All of it goes to your nano as one message, with the files and lines, and it can send the coding agent back with it. If the pull request has changed since you looked, you hear of it before anything is sent. [How it works](https://github.com/timborovkov/nanocrew/blob/main/docs/using.md#comment-on-changed-lines)
- **See what each coding agent does, and stop one by itself.** The ones your nanos send off are on a card in the chat, which says the code workplace, which agent it is and what it does right now. Click one for the task and every step. It stays once the work is over, and links to the pull request. The square stops that agent, while your nano and the others go on. Only you see all this. [How it works](https://github.com/timborovkov/nanocrew/blob/main/docs/coding.md#see-what-an-agent-does)
- **Hand many tasks to coding agents.** Three agents work at once, and the rest wait in line and start by themselves. You see what waits in the chat, and can stop it there. A nano now gets five rounds for each task instead of five in all, and up to 30 tasks, until you write again. Whoever runs Nanocrew can let more work at once with `CODING_AGENTS_AT_ONCE`. [What the limits are](https://github.com/timborovkov/nanocrew/blob/main/docs/coding.md#how-many-at-once-and-how-often)
- **Pictures on your ChatGPT plan.** Codex makes them on your coding computer, and they count towards your plan. Sign in to Codex once in Settings, under Models. Computers need internet access for it. OpenAI doesn't let other apps use a plan for sound, so dictation and reading aloud stay with your browser and device, or another provider. [What a plan covers](https://github.com/timborovkov/nanocrew/blob/main/docs/models.md#a-chatgpt-plan)
- **See what each of your models does.** After you connect a provider, Nanocrew shows what does the thinking, pictures, dictation, reading aloud and voice chats, already filled in. Change what you like, while you set up or in Settings, under Models.
- **Nanos follow the pull requests of their coding agents.** Turn on **Follow pull requests** for a code workplace. When GitHub Actions fails on a pull request from there, it has conflicts, or a reviewer with write access asks for changes, your nano sends the agent back to fix it. It tells you once it's ready to merge, and never merges by itself. After three tries in a row it asks you instead. It's off until you turn it on. [How that goes](https://github.com/timborovkov/nanocrew/blob/main/docs/coding.md#follow-pull-requests)
- **Choose when long chats are summed up.** In Settings, under Models, pick "Summarise long chats at": Automatic, or 20% to 80% of what the model can read. Later means that a nano has more of the chat in mind, but each step costs more. The page says how many tokens that is with your main model.
- **A terminal survives a lost connection.** Close your laptop for a moment or change networks, and what runs in a nano's terminal goes on. The page connects again by itself, within 10 minutes, and shows what you missed. The same goes for signing in to a coding agent on your phone, when you switch to another app for the code.
- **See which chats you haven't read.** When a nano is done, or couldn't finish, its row in the list gets a dot and bolder text until you open the chat, on your phone and on a computer. Reading it on one device clears it on the others.
- **HTML artifacts remember things.** Ask a nano for a poll, a shared checklist or a small app that keeps your settings, and it's all still there when you open it again, also in a new version. Some of it can be for everyone in the space, who see each change at once, and some only for you. Nanos can read and change the shared part. Artifacts you already have need a change by their nano first, unless they use the browser's own storage. [What it keeps, and who sees it](https://github.com/timborovkov/nanocrew/blob/main/docs/using.md#what-an-artifact-remembers)
- **Nanos can fix what breaks in their HTML.** When an artifact you have open runs into an error or can't load something, a bar under it says so, and **Ask to fix** writes the message to its nano for you. The nano sees what went wrong, so you don't have to describe it. It also hears of clear mistakes in its code as soon as it saves. Only you and a nano that works for you see your errors, and none are collected from public links. [What's reported](https://github.com/timborovkov/nanocrew/blob/main/docs/using.md#when-an-artifact-is-broken)
- **HTML artifacts can write to their nano.** Ask for a planner with a button that asks your nano to plan the week, or a form whose answers it works with. The artifact only puts the message together: a bar under it shows all of it, and nothing goes until you press **Send**. The nano answers in its chat, and treats the message as the artifact's words, not yours. A public link can't send anything. [How it works](https://github.com/timborovkov/nanocrew/blob/main/docs/using.md#when-an-artifact-writes-to-its-nano)
- **Files from your apps.** A nano can open what's attached to a mail in your connected Gmail, such as an invoice, and pictures and files that other apps send. They're saved on its computer. If you connected Gmail before, look at its new tool `save_attachment` once, in Settings, under Apps. Until then your nanos ask you before they use it. [How it works](https://github.com/timborovkov/nanocrew/blob/main/docs/connections.md#files-from-your-apps)
- **Files from your apps, however they send them.** Many apps answer with a link to a file, such as those you connect through Composio. Nanocrew now downloads it for your nano, also when its computer has no internet access. An API that you added with an OpenAPI description can send files too, up to 25 MB. On Ask, you're asked before a link is used. [What works for which app](https://github.com/timborovkov/nanocrew/blob/main/docs/connections.md#files-from-your-apps)
- **Use the API credits of your Claude plan.** Max, Ultra and Team plans include some each month, and your nanos can use them with an ordinary API key. Settings now says so where you connect Anthropic. [How to use them](https://github.com/timborovkov/nanocrew/blob/main/docs/models.md#a-claude-plan)
- **Nanos can send mail with Gmail.** Google asks you before a mail goes to someone else, and Nanocrew now shows you that question as a card. Before, sending failed. Other connected services that ask first work the same way. [When a service asks you](https://github.com/timborovkov/nanocrew/blob/main/docs/connections.md#when-a-service-asks-you)
- **Nanos can sort your mail in Gmail.** They can add labels, and move mail to the trash or out of spam. What asks you first stays up to your approval rules. If you connected Gmail before, sign in to it again. [What that takes](https://github.com/timborovkov/nanocrew/blob/main/docs/updates.md#from-033-to-the-next-version)
- **Answer a nano's question with a button in Telegram.** When a nano gives you options, press one there, as you click it in the app. The buttons go away once the question is answered, wherever that was. That also works for questions from routines, if you turned on **Show names and messages** in Settings, under General. In a Telegram group, a question stays text. [How it works](https://github.com/timborovkov/nanocrew/blob/main/docs/telegram.md)
- **Answer a nano's question with a button in Slack.** It works as in Telegram, in your own chat with the app. In a channel, a question stays text. If you set up Slack before this update, [turn the buttons on](https://github.com/timborovkov/nanocrew/blob/main/docs/updates.md#from-033-to-the-next-version) once. Until then you answer with a number, as before. [How it works](https://github.com/timborovkov/nanocrew/blob/main/docs/slack.md#when-a-nano-asks-you-something)
- **Nanos look at pictures on the web.** Give one the address of a chart, a diagram or another picture, and it tells you what it shows, without opening its browser. It needs a model that can see. [How a page is read](https://github.com/timborovkov/nanocrew/blob/main/docs/web-search.md#pictures)
- **Connect Outlook, its calendar and OneDrive.** Your nanos can search, sort and answer your mail, plan events, and find, add and share files, with a private Microsoft account or one from work. They're in Settings, under Apps. You register an app at Microsoft once, which is free, and at work an admin may have to approve it. Before a nano sends a mail or shares a file, it asks you, until you always allow it. [How to set it up](https://github.com/timborovkov/nanocrew/blob/main/docs/connections.md#microsoft)
- **Connect Google Maps or Mapbox.** Your nanos can then look up places, opening hours and routes. Both are in Settings, under Apps. You need an account of your own there, and pay above a free monthly limit, so nanos ask before each use until you always allow it. [What each can do](https://github.com/timborovkov/nanocrew/blob/main/docs/connections.md#google-maps)
- **Nanos read compressed data from the web.** When a site offers its data as a file such as `results.csv.gz` or `data.json.gz`, a nano can read it and look for words in it, also when its computer has no internet access. That works up to 5 MB unpacked, and for the first 400,000 characters. When a file or a page goes on after that, the nano now knows.
- **Nanos can pick a model for the nanos they make.** Ask for one with a cheaper or stronger model, or that thinks more or less, and your nano looks up what your providers have. On Ask and Auto you say yes first, on a card with the model and its provider. [Leading a team](https://github.com/timborovkov/nanocrew/blob/main/docs/using.md#several-nanos)
- **Nanos look at pictures on their computer.** A nano can check how a chart it drew turned out, and see pictures it downloaded or made. That needs a model that can look at pictures. [How it works](https://github.com/timborovkov/nanocrew/blob/main/docs/computers.md#pictures-among-its-files)
- **Write in a group without waking the nanos.** In a shared space, press the button with two people in the message box, and your messages are only for the other people: no nano answers, so they cost nothing by themselves. It stays on until you press it again. Nanos still read those messages the next time someone asks them something there. [What nanos read in a group](https://github.com/timborovkov/nanocrew/blob/main/docs/sharing.md#what-nanos-read-in-a-group)

Changed:

- **Nanocrew feels like an app on your phone.** A chat slides in the moment you tap it, and you can pull it away with a finger. Chats, Tasks, Approvals and You stay at the bottom. The list has more room, menus come up from the bottom, and the message box is one line until you type. Pull a chat's row to the left to pin or archive it, or rest a finger on it for more. A computer keeps its layout.
- **Archived nanos are out of the way.** They no longer sit below your chats. Press the name of your space above the list, then **Archived nanos**, to read or restore them. The search still finds them.
- **What a nano writes lines up with the message box.** In a wide window, its face now stands beside the column instead of pushing the words to the right.
- **Nanocrew gives memory back.** After a lot of work at once, the server kept much of the memory it had needed, most of all on hosts with many processors, such as Railway. Now it returns that right away. In our test, it went back to about 100 MB, where it had stayed at 250 to 400 MB.
- **Nanos cost less to run.** They read much less before each step: their instructions are shorter, and they look up tools that most chats never need, such as those for routines, lists and artifacts. In our tests, they read at least a third less in each step. What a nano may do and what asks you first stays the same. If a small model of your own doesn't look tools up, set [`TOOLS_ON_DEMAND=false`](https://github.com/timborovkov/nanocrew/blob/main/docs/models.md#tools-on-demand).
- **Long chats are summed up by the size of the model.** With one that reads around 400,000 tokens, that's now at 160,000 instead of 290,000, which costs less. With smaller ones it stays as it was. More of your own messages stay word for word.
- **Your first provider also brings a model for pictures**, if it has one, so nanos can make them without more setup. Each costs a few cents, and your nano asks first on Ask. Pick None in Settings, under Models, if you don't want that. If you connected a provider before this update, nothing changes for you.
- **Nanos work faster on your servers.** Within one task, commands over SSH to the same machine share a connection, so only the first has to sign in. It needs the newest computer image.
- Nanos can read parts of text files over 1 MB, such as logs and data, and pick how many lines.
- **Nanos only promise what they can keep.** One says that it'll come back to you later only if something will wake it for that, such as a routine, a long command, a subagent or a coding agent.
- **Subagents and coding agents get clearer tasks.** Nanos tell them the goal, the limits, what they may change and what proves that it's done.
- **Nanos ask the nano that would know.** Before one says that it doesn't know something, it asks a nano that's more likely to, such as the one that looks after your analytics.
- **Open chats use much less data.** While a nano writes, your browser only gets the new words, and when something in a long chat changes, only what's new. Before, both came in full each time. That helps most on a phone, and on a server where you pay for traffic.
- **The built-in search stops when nobody needs it.** After 15 minutes without a search, it gives back the 100 MB or so of memory it takes. The next search starts it again, which takes about a second. [How it works](https://github.com/timborovkov/nanocrew/blob/main/docs/web-search.md#the-built-in-search)
- **Chats open and switch faster.** You see the outline of the app at once while it loads, and logging in loads half as much. Replies are written more smoothly on slow devices. A page starts with far fewer files, long chats and groups load and update sooner, most of all with nanos that have done a lot, nanos begin to answer sooner in them, and going back to your list on a phone is smoother. Lists that link to other lists open faster too.
- **Less to read before you start.** Making an account asks for your password once. Approval modes say in a line what they do, and the rest when you open it. A new group or routine no longer needs a name, and error pages say what happened in plain words.
- **Long chats with OpenAI's newest models cost less.** From GPT-6.2 on, a nano's instructions were charged in full at each step. Now they're cached, also on a ChatGPT plan.
- **Costs from OpenRouter and xAI are what they charged**, no longer an estimate.

Fixed:

- **Clicking a quote of an older message in a group** now brings you to that message. Before, it did nothing once the message was no longer on the page.
- **Nanos know that they have The Timeline.** With many apps connected, a nano could say it had no access to your work history. Now it knows that it has it and what it's for. For questions to The Timeline's own agent, press the new **Sign in to allow questions** under Work history. [Look something up](https://github.com/timborovkov/nanocrew/blob/main/docs/work-history.md#look-something-up)
- **Going back on an iPhone shows your chats.** When you pulled a chat back from the edge of the screen, an empty copy of it was underneath, and your list only jumped in at the end.
- A long chat could open away from its latest message on an iPhone. It now stays at the end while the rest loads.
- **Nanos know what to do with a file they can't read on the web.** Before, a picture, an archive and a video all got the same answer, so a nano often tried again. Now it hears what the file is, how large it is, and which of its own tools can use it, or that it can't get the file.
- **The built-in search fails far less often.** A search showed as failed when Google had answered that there's nothing and only DuckDuckGo refused. Now it only fails when neither answers. DuckDuckGo is only asked when Google finds nothing, and never twice within five seconds, so it refuses less. When both refuse, nanos are told to stop searching for a while.
- Nanos can read web pages that have a stray NUL character in them, such as in a script. Before, they took such a page for a file.
- A nano that looked at its desktop, or did something there, sometimes waited a minute and then couldn’t see it.
- **Pausing your nanos ends what they left running.** A command that a nano was waiting for went on after you paused all your nanos or left a space, and could wake the nano again. Now it ends.
- **One nano in trouble no longer holds up the others.** After a restart, work that couldn't be picked up again kept other nanos waiting too.
- **Notes on tasks don't get lost.** When a nano adds a note without moving the task, it now hears that the note wasn't kept, and can write a comment instead.
- **WhatsApp says why it's silent.** If Meta can't charge for messages, restricted the account or lost the number's registration, Settings tells you. Messages that it refuses for that wait instead of getting lost.
- **Busy chats hold up nobody else.** A Telegram group or a WhatsApp chat that gets too much at once no longer stops your other chats.
- **Telegram groups that grow keep their nano.** Messages on their way follow a group that Telegram gives a new ID.
- **Lark catches up on what you wrote** while the server was down, up to 200 messages in a chat.
- **Slack asks you to sign in again when it has to.** Before, an ended sign-in looked like a server that doesn't work. A wrong client ID or secret is now noticed when you enter it.
- When you reach a spending limit at OpenAI, your nano says so instead of telling you to try again in a minute.
- On a ChatGPT plan, you see what the model says when it declines something.
- DeepSeek's own API works with tools. Its models answer there without thinking first.
- A chat no longer shows its beginning for a moment before it jumps to the end.
- When a terminal or a screen can't open, you see the whole reason, such as the command to run.
- With a keyboard, you can skip the sidebar, and forms in Settings keep your place.
- Prices in Teams look like prices and not like a formula.
- The text on a connecting terminal can be read in the light theme.
- An install without `APP_NAME`, such as one that doesn't use the Docker image, showed “Laravel” at the top of the sidebar and as the sender of mail.

Security:

- **Nanos can't save keys and passwords to their memory.** When one tries, what looks like a key or a password is refused, and the chat says why without showing it again, with a link to where it goes: your keychain for logins, Apps for keys. Nanocrew can't recognise every one. What you type into a memory yourself is saved as it is. [Memory](https://github.com/timborovkov/nanocrew/blob/main/docs/using.md#memory-and-skills)
- **Pictures in Teams come as links.** Teams could load a picture in an answer by itself, and its address can hold words from the chat. So a nano that a page or a file had tricked could have sent some out. Now nothing loads until you open the link.
- A rule that blocks the desktop, or always asks about it, also counts for the commands of subagents that open windows there.
- A stranger who opens many connections can no longer keep [your own computers](https://github.com/timborovkov/nanocrew/blob/main/docs/computers.md#your-own-computer) from staying connected. Behind your own proxy, set [`TRUSTED_PROXIES`](https://github.com/timborovkov/nanocrew/blob/main/docs/server.md#your-own-proxy), so that each address only gets its share.
- There’s a limit to how many connections for phone calls strangers can open.
- With 46elks, once a connection has named its call, someone who shows a caller’s number as theirs can’t take over that caller’s connection.
- **OpenAI and xAI are asked not to store your nanos' answers.** Before, both kept them in your account there for 30 days. They can still keep a copy for a while to look for abuse.
- **Keys stay out of work reports.** A key with an invisible character in it could get into a report to your work history. It's now left out like any other.

## 0.3.3

Nothing needs a setting before you update. Apps you connected before stay as they are.

New:

- **Connect apps with an API key.** HubSpot, Slack and Asana no longer need a client ID and secret: make a key on their page, paste it, and it works. Another 17 apps in the list take a key too if you'd rather not sign in, such as Notion, Linear, Stripe and Sentry. Google has no keys for this, so Calendar, Gmail and Drive still need their set-up. [Which apps take one](https://github.com/timborovkov/nanocrew/blob/main/docs/connections.md#with-an-api-key)

Changed:

- **PDFs open as their real pages.** Press one in a chat, and you see its pages beside it, also when it was scanned. Before, you only got the text in it, without its layout or pictures. That text is still in the menu, to read or copy.

Fixed:

- Typing in a long chat no longer freezes and then shows several letters at once. While nanos worked, your browser saved the whole chat again after each of their steps, and your letters had to wait for that. Now it saves it once, when you leave the page.
- Typing next to a nano's live screen no longer gets slow when something moves there, such as an ad or a video. Your letters come first, and the picture catches up when you pause.
- The same goes for HTML that's open beside a chat. In some browsers, such as Safari and Firefox, an animation in it that takes a lot of work held up every letter. Now it holds still while you type, and leaves room for the rest of the page.
- Typing no longer falls behind when your browser has extensions such as an ad blocker. They look through the page after every change in it, and each letter made four. Now a letter only changes the box you type in.
- A chat opens again after a model garbled a step, such as making an artifact. Before, that could keep the page from loading, and the nano from answering there.

## 0.3.2

Nothing needs a setting before you update. **Do you use Slack, Teams or Lark?** They need [one more step](https://github.com/timborovkov/nanocrew/blob/main/docs/updates.md#from-031-to-032) for what's new here. Until then they work as before.

New:

- **Get files from your nanos right in the chat.** Ask for a file, and it's there to open or download with one press. Ask for a PDF, and a nano makes one of its Markdown, HTML or plain text in a single step, with pictures and page numbers. If you asked in Telegram, Slack, WhatsApp or Lark, the file arrives there too, and in Teams, by SMS or mail you get a link. Before, it had to find its own way each time, and could only tell you where the file was. Slack and Lark need [a new permission](https://github.com/timborovkov/nanocrew/blob/main/docs/updates.md#from-031-to-032) for that.
- **Talk to your nanos in group chats.** Add the bot to a Telegram group, a Slack channel, a Teams channel or group chat, or a Lark group, and mention it. Your nano answers there, for everyone to read. What it asks you stays in your own chat with it, and what else people say in the group isn't kept. Slack, Teams and Lark need [one more step](https://github.com/timborovkov/nanocrew/blob/main/docs/updates.md#from-031-to-032) if you set them up before. WhatsApp doesn't let a bot into your groups.

## 0.3.1

Nothing needs a setting before you update.

Fixed:

- While nanos worked, what you typed could still freeze for a few letters in a long chat, each time one finished a step or a message came in. Now your letters come first there too.

## 0.3.0

**Do you have 0.2.0?** Nothing needs a setting before you update. Read [what changes by itself](https://github.com/timborovkov/nanocrew/blob/main/docs/updates.md#from-020-to-030).

New:

- **Let it work on your own computer.** Connect your Mac or Linux computer in Settings, under My computers, and the nanos you pick can run commands there. You see each command and say yes first, unless you turn that off. The program connects out only, and one command there stops everything.
- **See pull requests in the chat.** When a coding agent or a nano opens one, it gets a card in the chat that says how it stands: draft, checks, review, merged. Look at the changed lines beside the chat, or go to GitHub from there. Coding agents now push their work and open a pull request by themselves, unless you say not to.
- **Let it pay, one yes at a time.** Save a payment card in your keychain, and a nano can pay at some shops with its browser. You say yes to every payment and it never sees the number. Where that doesn't work, you pay in its browser yourself.
- **Have pictures made.** Pick a picture model in Settings, under Models, and your nanos can make pictures and change ones you send. It works with OpenRouter, OpenAI, Google Gemini, xAI or your own server, and is off until you pick one. Each picture counts towards your spending limit, one request gets 10 at most, and a failed one is never tried again by itself.
- **Models for coding, writing and reviews.** Pick one for each in Settings, under Models, and your nanos hand it that work. The one for reviews also checks whether a nano is done with what it keeps at. The chat shows which model did what. Until you pick one, nothing changes.
- **Answer with a click.** When a nano needs you to choose, it can ask with two to four options, in its own chat or in a group. Click one or write your own answer. In Telegram and other chat apps, the options come as a list.
- **Correct a mail before it goes out.** When a nano wants to answer someone's mail, press **Edit** on the card, change the text and send it. What you leave there is what goes out, and your nano is told.
- **Give a nano to someone else.** Save it as a file from the menu in its profile, with the skills, routines and memories you tick, and they can import it into their own Nanocrew. Keys and connections never go in.
- **Have memories tidied at night.** Turn it on in Settings, under Shared memory, and a model merges what your nanos remember twice, updates what changed and forgets what's over. What you wrote yourself stays as it is. Each nano's memory shows what changed and why, and you can undo it for seven days.
- **Artifacts from files.** A nano can make an artifact of a file on its computer as it is, up to 200 KB, instead of writing all of it out again.

Changed:

- Apps moved from the row below your chats into the Account menu, above Settings.
- On a phone or tablet, Enter starts a new line in your message, and the button sends it. Ctrl+Enter or ⌘+Enter still sends with a keyboard.
- A nano you began to make is still there when you leave the form and come back.
- In Settings, People is now called Name and people, because that's where you rename a space.
- Chats, groups and saving answer faster, most of all with several groups, because a page only looks up what it shows.
- With many connected tools, a nano's steps begin sooner. Limits on spending and chats with many pictures cost less time too.
- **Providers get a key for each chat.** OpenAI, OpenRouter, xAI, Mistral, Fireworks, Kimi and Together can use it to find what they still have of a chat, which costs less than reading it again. It's a random-looking text that says nothing about you or the chat. If you use OpenRouter, its log now groups requests by it.

Fixed:

- While a nano was writing, what you typed could show up only once you stopped, in a long chat that was just opened or during a very long reply. Now the chat waits for you, and your letters come first.
- With about five tabs open and no HTTPS, the next one didn't load any more. Now all tabs share one connection.
- Pasting a very long text into a message cut off its end without a word. Now all of it stays, and you hear that it's too long to send.
- A nano that keeps at a goal took its next turn at once, though it was waiting for a command to finish.
- What you asked for on a voice call could get lost if you hung up right after.
- Chats in Telegram that had to wait could hold up the messages for everyone else.
- A line of code longer than a message in Lark could crash the server.
- A list with a field that leads to the same list showed no titles there on a page.
- On a phone, scrolling through the names after an @ picked one.
- Screen readers didn't say when a nano had answered. Now they read out its answer.
- Pasting a picture into a group's message did nothing. Now you hear that groups only take text.
- Someone who left a space kept some of their settings for its nanos, and had them again on coming back.

Security:

- What you had typed for a routine stayed in the browser after logging out, until the page was loaded again.
- A card's number could get into the name you give it, if more digits stood right next to it.

## 0.2.0

**Do you have 0.1.0?** Read [what changes when you update](https://github.com/timborovkov/nanocrew/blob/main/docs/updates.md#from-010-to-020) first. It takes a minute, and two of the changes can need a setting before you start.

What you can do now:

- **Teach a nano once.** Correct how it does something, and it writes that down as a skill or a memory for next time. After a longer chat it also looks back by itself, and says in a sentence what it learned.
- **Hand it your code.** Sign in once to Claude Code, Codex, Grok Build or Mistral Vibe, on a computer that's only yours, and your nanos can send it off to work in your GitHub repositories and tell you how it went. Tell a nano which repository, and it sets that up once you say yes. One GitHub token can sign in git and gh for all your nanos.
- **Call and text with more phone companies.** Besides Twilio, your nanos can now make and take calls and text through Telnyx or 46elks. You can use one for calls and another for texts, and Twilio keeps working as it is.
- **Keep everyone up to date.** Connect [The Timeline](https://thetimeline.cc) in Settings, under Work history, and nanos report there what they worked on, what was decided and what's still open. Your team and your other nanos can look it up later. You choose which nanos report, and tell them what to leave out.
- **See it on video.** A nano records its browser or desktop to show that something works, or to make a demo, and cuts the video, adds captions and titles, and hands it to you in the chat.
- **Let it sign in to websites.** Save a login in your keychain, or enter it when a nano asks in the chat. The nano signs in with its browser and never sees the password.
- **Plan work together on the board.** Nanos add, change and move tasks and comment on them, and a nano that leads others can split a goal into tasks.
- **Get fewer questions.** New accounts start on Auto: a model checks what a nano wants to do, and you're asked when it isn't sure. If that model doesn't answer, your backup model checks instead. Your account keeps the mode it has. What still waits for you, from every chat, is on one page.
- **Leave longer work to it.** When a model doesn't answer, a nano tries again and can go on with a backup model you pick. It shortens long chats to fit each model, and can search them for what was said before.

Also new:

- Choose how much your nanos think, for all of them or for one.
- Quote part of a message, and answer several at once, in groups too.
- Files open beside the chat, and artifacts can hold pictures and use well-known libraries.
- Open a nano's screen over the whole window, use a terminal on its computer, and watch each subagent on a desktop of its own.
- Browse what Composio can connect. If you use it, nanos can offer you those apps too.
- Put your pins in order. Below them, whatever you used last is on top.
- Deploy on Railway with a button.
- Long chats, the board and the settings respond much faster.

Fixed:

- **In a shared space, everyone could read what was said on your calls and in your meetings.** Now only you can, and others only see that it's over and what the nano wrote about it. Copies from before are still on the nano's computer. If you want them gone, ask it to delete them from its `uploads` folder.
- A nano could stop without a word when a model's answer came back empty or broke off. Now it tries again.
- With most providers, a very long chat could fail because summing it up was cut off after 30 seconds.
- Long answers from Anthropic's models were cut off.
- A spending limit could take effect too late while the list of prices was slow to load.
- Builds and type checks of ordinary projects ran out of memory on a nano's computer. It now gets up to 4 GB instead of 2 GB.
- On a phone, the page slid around, the keyboard could cover the bar on top, and long names pushed the buttons of a dialog off the screen.
- The message box could cover the buttons under the last message.

New things that can leave your server, and how to turn them off:

- **A usage report** goes out once a day, with counts and no names, content or addresses. You see a notice first, and [`TELEMETRY=off`](https://github.com/timborovkov/nanocrew/blob/main/docs/telemetry.md) ends it. Errors to your own Sentry and AI traces to a service like Langfuse are there if you set them up.
- **Libraries and fonts** in HTML that nanos make can load from sites such as jsDelivr and Google Fonts when you open it. Whoever runs the install can turn that off in Settings, under Privacy.
- **Reports to The Timeline** only go out once you connect it. You turn them off in Settings, under Work history.

From this version on, Nanocrew is under the MIT licence.

It's still early, so expect rough edges. Before you put it on a server, read [Security and known limits](https://github.com/timborovkov/nanocrew/blob/main/docs/security.md).

## 0.1.0

The first release. Nanocrew gives you AI teammates, called nanos, on a computer or server of your own.

- **Nanos** have a job, a memory and a computer of their own, with tools for code and documents, a browser and a desktop. You can watch them work, and take over.
- **They ask first.** By default a nano waits for your OK before it runs a command, changes a file or opens a web page. It asks about a web search only when the words look private. You decide what it may do by itself.
- **They work together,** in group chats, by asking each other, as a team that one of them leads, and with subagents.
- **They work by themselves,** on a schedule, when another app calls, or at something big until it's done.
- **They make things:** pages with charts, documents, slides, small apps, and lists you work in together.
- **They talk.** Speak with a nano, let it make phone calls for you, or have it join a meeting and write it up.
- **Your model.** Anthropic, OpenAI, OpenRouter, Gemini, xAI, a ChatGPT plan, or one of your own with Ollama.
- **Your apps.** Google Calendar, Slack, GitHub, Notion and others, any MCP server, and APIs with an OpenAPI description.
- **Where you are.** In the browser, as an app on your phone, and in Telegram, Slack, WhatsApp, Microsoft Teams, Lark, by SMS and by email.
- **For more than one person.** Spaces you share, passkeys, single sign-on, and a board for your tasks.
- **Yours to keep.** Backups on a schedule, and an import from Grok Bot, OpenClaw, Hermes, ChatGPT and Claude.

It's early, so expect rough edges. Before you put it on a server, read [Security and known limits](https://github.com/timborovkov/nanocrew/blob/main/docs/security.md): Nanocrew controls Docker, which amounts to root on the machine.

Did you build Nanocrew yourself before this? [Read what changed](https://github.com/timborovkov/nanocrew/blob/main/docs/updates.md#if-you-built-it-before-010).
