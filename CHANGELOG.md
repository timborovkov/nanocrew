# What's new

Each release has a heading with its version, and what's below it goes into the release on GitHub. [Update Nanocrew](docs/updates.md) says how to get one.

## 0.2.0

**Before you update,** read [what changes from 0.1.0](https://github.com/timborovkov/nanocrew/blob/main/docs/updates.md#from-010-to-020). In short:

- If `SANDBOX_IMAGE` in `.env` names `nanocrew-computer`, take that line out. That image is gone.
- On a server with 4 GB of memory or less, set `SANDBOX_MEMORY=2g`. Each nano's computer may now use up to 4 GB instead of 2 GB.
- If you're on Auto and never picked a checking model, you'll be asked less. The model your nano uses [now checks what it does](https://github.com/timborovkov/nanocrew/blob/main/docs/models.md#the-model-that-checks-actions). To be asked each time, choose Ask in Settings, under Approvals.
- Nanocrew now sends a small usage report each day, without names, content or addresses. Whoever runs the install sees a notice first. `TELEMETRY=off` in `.env` [turns it off](https://github.com/timborovkov/nanocrew/blob/main/docs/telemetry.md).

**New**

- **New accounts start on Auto.** A model checks what a nano does, and asks you when it isn't sure. Accounts you already have keep their mode.
- **Logins for websites.** Save one in the [keychain](https://github.com/timborovkov/nanocrew/blob/main/docs/keychain.md), or enter it when a nano asks in the chat. The nano signs in with its browser and never sees the password.
- **Claude Code.** Nanos can [hand coding to it](https://github.com/timborovkov/nanocrew/blob/main/docs/coding.md). You sign in once, on a computer of your own, and say which repositories it may work in.
- **Videos.** Nanos [record their browser or desktop](https://github.com/timborovkov/nanocrew/blob/main/docs/computers.md#videos), and edit what they recorded.
- **Nanos learn.** When you correct one, it keeps that as a skill. It also [looks back at longer chats](https://github.com/timborovkov/nanocrew/blob/main/docs/using.md#memory-and-skills), which takes a few requests to its model. You can turn that off.
- **Approvals on one page.** Everything that waits for your OK is in one place, from all chats, groups and spaces.
- **Tasks.** Nanos can add, change and move tasks on the board, and comment on them.
- **Better answers to a message.** Quote any part of it, or several parts in one message, in groups too.
- **Files open beside the chat,** such as Markdown, code, pictures and the text of a PDF.
- **A terminal** on a nano's computer, for you.
- **Desktops.** Nanos can start the apps they build on their desktop, and each subagent has a desktop of its own.
- **How much nanos think.** Choose low, medium or high, for all of them or for one.
- **A backup model** that goes on when yours doesn't answer. It's off until you pick one.
- **GitHub.** One token can sign in `git` and `gh` for all your nanos.
- **Artifacts in HTML** can use pictures from the nano's computer, and libraries and fonts from a few well-known sites. Those sites see the IP address of whoever opens one. You can [turn that off](https://github.com/timborovkov/nanocrew/blob/main/docs/security.md#html-that-nanos-make).
- **Apps.** Composio has a library to browse, and nanos can offer to connect an app through it. Treg also takes an API key.
- **Errors and AI traces** can go to your own Sentry, and to a service such as Langfuse. Both are off until you set them up.
- **Deploy on Railway** with [one button](https://github.com/timborovkov/nanocrew/blob/main/docs/railway.md).

**Better**

- Long chats, the board and settings are much faster, also while nanos work.
- Settings has more room and one list of pages. Tasks, Approvals and Apps are below the chats.
- On a phone, more nanos fit on the screen, the page stays still above the keyboard, and the app's icon can show how many approvals wait.
- The nano or group you used last is on top of the list, and you can put your pins in order.
- Nanos save to memory without asking. What they wrote after reading something from outside is marked until you've looked at it.
- Long work goes on when a model doesn't answer or a chat gets too long for it, and nanos can search their chat for what they no longer see.
- Nanos can search the files on their computer, and change several places in a file at once.
- Their computers have Node.js 26.
- Settings has a link to report a problem.
- Nanocrew is under the MIT licence from this version on. 0.1.0 stays under Apache 2.0.

**Fixed**

- In a shared space, what was said on a phone call or in a meeting is now only for the person it was for. Before, others there could open the file, and their models got the transcript.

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
