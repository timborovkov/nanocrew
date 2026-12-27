<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="resources/brand/logo-on-dark.svg">
    <img src="resources/brand/logo.svg" width="329" height="64" alt="Nanocrew">
  </picture>
</h1>

**AI teammates your company owns.** They finish work in the apps you use, on your own servers, with the AI you choose. Nanocrew is free and open source.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/chat-dark.webp"><img src="docs/images/chat-light.webp" alt="Mara asks what November cost. Ledger, one of three nanos in the list on the left, answers with a page that has a chart, and says in two points what went up." width="980"></picture>

Each teammate is a **nano**. You give it a job, and write to it as you would to a colleague. It has a memory and a computer of its own, and thinks with the AI model you choose.

[Try it](#try-it) · [What nanos can do](#what-nanos-can-do) · [What stays with you](#what-stays-with-you) · [Guides](docs/README.md)

## What nanos can do

**They finish what you hand over.** Tell a nano what you need, and it comes back with the result, such as a report, a bug fixed or a customer answered. If it's something big, tell it to [keep at it](docs/using.md#chat). It then goes on by itself until a second look at the work says it's done.

**They learn how your company works.** You, the people you share a space with and your nanos work from one board. Correct a nano, and it writes down how you want it done next time.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/tasks-dark.webp"><img src="docs/images/tasks-light.webp" alt="The board of Halden Coffee, with the columns To do, Doing, Review and Done. Each card says what to do and who does it, and some have a date." width="980"></picture>

**They use the web like you do.** Watch a nano work in its browser, and take over whenever you like.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/browser-dark.webp"><img src="docs/images/browser-light.webp" alt="The nano’s browser, live, on a supplier’s shop with two sacks of coffee filled in. A button below says Take control." width="700"></picture>

| They turn work into pages you can share                                                                                                                                                                                                                  | They work together, with you and your team                                                                                                                                                                                                                                                                  |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/page-dark.webp"><img src="docs/images/page-light.webp" alt="The page Costs in November, with a chart by month, what was spent and what’s still to pay." width="480"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/group-dark.webp"><img src="docs/images/group-light.webp" alt="A group chat about a gift box. Scout finds the cheapest box, Ledger works out the cost, and Pip writes a line for the shop when Jonas asks." width="480"></picture> |

| They start the day before you do                                                                                                                                                                                                                                | And you can step in from your phone                                                                                                                                                                                                                                                   |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/phone-chat-dark.webp"><img src="docs/images/phone-chat-light.webp" alt="A chat on a phone. Pip sums up the morning’s mail and writes an answer to a customer." width="390"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/phone-approval-dark.webp"><img src="docs/images/phone-approval-light.webp" alt="A chat on a phone. Scout says what two sacks of coffee cost and waits for an OK to place the order." width="390"></picture> |

They also:

- run commands, and make files such as spreadsheets and slides
- work on code in [your GitHub repositories](docs/computers.md#github-gitlab-and-other-tools), once their computers have internet access
- hand coding to [Claude Code, Codex, Grok Build or Mistral Vibe](docs/coding.md), on your own plan
- run commands on [your own Mac or Linux computer](docs/computers.md#your-own-computer), if you connect it and say yes
- [record and edit videos](docs/computers.md#videos), such as a demo of what they built
- remember what matters, so you don't explain it twice
- work by themselves, on a schedule or when another app calls
- write documents and code, and make drawings, which open beside the chat
- keep lists you work in, such as a small CRM or an expense tracker
- use your other services, such as Google Calendar, Slack, GitHub and Notion
- [report what they worked on](docs/work-history.md), what was decided and what's still open, to a history your team and other nanos can read, once you connect The Timeline
- [join a Zoom, Google Meet or Microsoft Teams meeting](docs/meetings.md) and write it up, once you connect a service for it
- [phone someone for you](docs/calls.md), such as a restaurant, after you said yes, once you connect Twilio, Telnyx or 46elks
- search the web without a key or an account, through [a search that comes with Nanocrew](docs/web-search.md)
- reach you in Telegram, Slack, WhatsApp, Microsoft Teams, Lark, by SMS, [by email](docs/mail.md) or with a notification

**You decide how far they go on their own.** Let them get on with it, have a model check each step, or see it yourself first. New accounts start on Auto, where [the checking model](docs/security.md#when-nanos-ask-you) asks you when it isn't sure. You change that in Settings, under Approvals.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/approval-dark.webp"><img src="docs/images/approval-light.webp" alt="An email to a courier, asking for €212 back. Under it: Send this email with Mail? The buttons are Allow once, Always allow and Deny." width="608"></picture>

Install it as an app [on your phone and computer](docs/phone.md), from the browser.

Coming from Grok Bot, OpenClaw, Hermes, ChatGPT or Claude? [Bring your bots over](docs/import.md).

## What stays with you

There's no Nanocrew account and no Nanocrew cloud. Chats, files, memories and backups are on your machine, and saved keys and sign-ins are encrypted there.

Some things do go out, and you decide about each:

| What goes out                                                     | Who gets it                                                                       | How to keep it in                                                                          |
| ----------------------------------------------------------------- | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| What a nano reads and writes as it works                          | The provider of the model you choose                                              | Use [a model of your own](docs/models.md#ollama), with Ollama for example                  |
| Web searches, and visits to web pages                             | Google and DuckDuckGo, and the sites, with your server's address but not who asks | [Turn search off](docs/web-search.md) or choose another service, and block sites           |
| What a nano sends, buys or changes                                | Whoever it's for                                                                  | A model checks it first. [Set nanos to Ask](docs/security.md#when-nanos-ask-you) to see it |
| What you use an app or a service for                              | That service, such as Telegram or Google Calendar                                 | Nothing is connected until you do it                                                       |
| A daily count of what's used, without names, content or addresses | The people who make Nanocrew, once a notice told you and a day has passed         | `TELEMETRY=off`. [This is all of it](docs/telemetry.md)                                    |
| Requests for new prices and images                                | [models.dev](https://models.dev) and GitHub, with your server's address           | `MODEL_LIST_URL=off`, and [images of your own](docs/computers.md#build-the-image-yourself) |

Each nano has a computer of its own, which starts without internet access on your machine. What it runs there can't get at what its browser is signed in to.

Use a model from Anthropic, OpenAI, OpenRouter, Gemini or xAI, one of your own with Ollama, or your ChatGPT plan. You pay its provider, and can [set a limit](docs/costs.md#set-a-limit).

## Try it

### On your computer

You need [Docker](https://docs.docker.com/get-started/get-docker/) with Compose 2.24 or newer, and about 8 GB of disk space. On Windows, use [WSL](https://docs.docker.com/desktop/features/wsl/).

```sh
mkdir nanocrew && cd nanocrew
curl --fail --location --remote-name https://github.com/timborovkov/nanocrew/releases/latest/download/compose.yaml
docker compose up --detach --wait
```

Open <http://localhost:8000> and sign up. Nanocrew takes you through the rest, starting with a model. The first account owns the install.

Nanocrew controls Docker, which amounts to root on the machine, so run it only where that's fine. [The install guide](docs/install.md) has the details.

### On Railway

No server to look after, and each nano gets a virtual machine of its own, which costs nothing while it sleeps. You need Railway's Hobby or Pro plan.

[![Deploy on Railway](https://railway.com/button.svg)](https://railway.com/new/template/nanocrew)

[The Railway guide](docs/railway.md) says what to do after that.

### On a server of your own

[Run it on a server](docs/server.md) with your domain and HTTPS.

It's early, so expect rough edges, and [make backups](docs/backups.md). [The changelog](CHANGELOG.md) says what's new.

## Guides

- [What you can do with your nanos](docs/using.md)
- [Settings](docs/configure.md), [models](docs/models.md) and [costs](docs/costs.md)
- [Computers, browser and desktop](docs/computers.md), and [where they run](docs/places.md)
- [Work history](docs/work-history.md), [web search](docs/web-search.md), [meetings](docs/meetings.md), [phone calls](docs/calls.md), and [routines from other apps](docs/routines.md)
- [Telegram](docs/telegram.md), [Slack](docs/slack.md), [WhatsApp](docs/whatsapp.md), [Microsoft Teams](docs/teams.md), [Lark and Feishu](docs/lark.md), [SMS](docs/sms.md), [email](docs/mail.md), [notifications](docs/notifications.md) and [sharing](docs/sharing.md)
- [Backups](docs/backups.md) and [updates](docs/updates.md)

[All guides](docs/README.md) are in one list.

## Security

- Nanos run commands a model wrote, so it's for you and people you trust.
- Read [Security and known limits](docs/security.md) before you put it on a server, and [report holes privately](SECURITY.md).

## Help build it

Nanocrew is written in Rust with [Laravel for Rust](https://github.com/laravel/rust), and React. [CONTRIBUTING.md](CONTRIBUTING.md) says how to report a bug or send a change.

## License

[MIT](LICENSE). Code from other projects is listed in [NOTICE](NOTICE).
