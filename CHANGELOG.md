# What's new

Each release has a heading with its version, and what's below it goes into the release on GitHub. [Update Nanocrew](docs/updates.md) says how to get one.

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
- **Websites too.** Save a login, and a nano signs in with its browser and never sees the password.
- **Where you are.** In the browser, as an app on your phone, and in Telegram, Slack, WhatsApp, Microsoft Teams, Lark, by SMS and by email.
- **For more than one person.** Spaces you share, passkeys, single sign-on, and a board for your tasks.
- **You see what leaves.** A small usage report is on, which you're told about first and can [turn off](https://github.com/timborovkov/nanocrew/blob/main/docs/telemetry.md). Errors to your own Sentry and AI traces to a service like Langfuse are there if you set them up.
- **Yours to keep.** Backups on a schedule, and an import from Grok Bot, OpenClaw, Hermes, ChatGPT and Claude.

It's early, so expect rough edges. Before you put it on a server, read [Security and known limits](https://github.com/timborovkov/nanocrew/blob/main/docs/security.md): Nanocrew controls Docker, which amounts to root on the machine.

Did you build Nanocrew yourself before this? [Read what changed](https://github.com/timborovkov/nanocrew/blob/main/docs/updates.md#if-you-built-it-before-010).
