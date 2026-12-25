<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="resources/brand/logo-on-dark.svg">
    <img src="resources/brand/logo.svg" width="329" height="64" alt="Nanocrew">
  </picture>
</h1>

Nanocrew gives you AI teammates that do real work for you, on a computer or server of your own.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/chat-dark.webp"><img src="docs/images/chat-light.webp" alt="Mara asks what November cost. Ledger, one of three nanos in the list on the left, answers with a page that has a chart, and says in two points what went up." width="980"></picture>

Each teammate is a **nano**. You give it a job, and write to it as you would to a colleague. It has a memory and a computer of its own, and thinks with the AI model you choose.

## What nanos can do

**They ask you first.** Before a nano sends, buys or changes something, you see exactly what, and say yes or no. You decide what needs your OK.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/approval-dark.webp"><img src="docs/images/approval-light.webp" alt="An email to a courier, asking for €212 back. Under it: Send this email with Mail? The buttons are Allow once, Always allow and Deny." width="608"></picture>

**They use the web like you do.** Watch a nano work in its browser, and take over whenever you like.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/browser-dark.webp"><img src="docs/images/browser-light.webp" alt="The nano’s browser, live, on a supplier’s shop with two sacks of coffee filled in. A button below says Take control." width="700"></picture>

| They turn work into pages you can share                                                                                                                                                                                                                  | They work together, with you and your team                                                                                                                                                                                                                                                                  |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/page-dark.webp"><img src="docs/images/page-light.webp" alt="The page Costs in November, with a chart by month, what was spent and what’s still to pay." width="480"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/group-dark.webp"><img src="docs/images/group-light.webp" alt="A group chat about a gift box. Scout finds the cheapest box, Ledger works out the cost, and Pip writes a line for the shop when Jonas asks." width="480"></picture> |

| They start the day before you do                                                                                                                                                                                                                                | And you can say yes from your phone                                                                                                                                                                                                                                                   |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/phone-chat-dark.webp"><img src="docs/images/phone-chat-light.webp" alt="A chat on a phone. Pip sums up the morning’s mail and writes an answer to a customer." width="390"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/phone-approval-dark.webp"><img src="docs/images/phone-approval-light.webp" alt="A chat on a phone. Scout says what two sacks of coffee cost and waits for an OK to place the order." width="390"></picture> |

They also:

- run commands, and make files such as spreadsheets and slides
- remember what they learn, and follow steps you wrote down for them
- work by themselves, on a schedule or when another app calls
- write documents and code, and make drawings, which open beside the chat
- keep lists you work in, such as a small CRM or an expense tracker
- use your other services, such as Google Calendar, Slack, GitHub and Notion
- [join a Zoom, Google Meet or Microsoft Teams meeting](docs/meetings.md) and write it up, once you connect a service for it
- [phone someone for you](docs/calls.md), such as a restaurant, after you said yes, once you connect Twilio
- search the web without a key or an account, through [a search that comes with Nanocrew](docs/web-search.md)
- reach you in Telegram, Slack, WhatsApp, Microsoft Teams, Lark, by SMS, [by email](docs/mail.md) or with a notification

You and the people you share a space with also have a board for what there is to do. Nanos don't see it yet.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/tasks-dark.webp"><img src="docs/images/tasks-light.webp" alt="The board of Halden Coffee, with the columns To do, Doing, Review and Done. Each card says what to do and who does it, and some have a date." width="980"></picture>

Install it as an app [on your phone and computer](docs/phone.md), from the browser.

Use a model from Anthropic, OpenAI, OpenRouter, Gemini or xAI, one of your own with Ollama, or your ChatGPT plan.

It's early, so expect rough edges. There's no release yet, so for now you build it yourself.

## Try it

You need [Docker](https://docs.docker.com/get-started/get-docker/) with Compose 2.24 or newer, 4 GB of free memory and 15 GB of disk space. The first start takes about 10 minutes on four cores. On Windows, use [WSL](https://docs.docker.com/desktop/features/wsl/).

Nanocrew controls Docker, which amounts to root on the machine, so run it only where that's fine.

```sh
git clone https://github.com/timborovkov/nanocrew && cd nanocrew
printf 'COMPOSE_FILE=compose.yaml:compose.build.yaml\nCOMPOSE_PATH_SEPARATOR=:\n' >> .env
chmod 600 .env
docker compose up --build --detach --wait
```

Open <http://localhost:8000>, sign up, and connect a model in Settings, under Models. The first account owns the install.

[The install guide](docs/install.md) has the details. You can also [run it on a server](docs/server.md) or [on Railway](docs/railway.md).

## Guides

- [What you can do with your nanos](docs/using.md)
- [Settings](docs/configure.md), [models](docs/models.md) and [costs](docs/costs.md)
- [Computers, browser and desktop](docs/computers.md), and [where they run](docs/places.md)
- [Web search](docs/web-search.md), [meetings](docs/meetings.md), [phone calls](docs/calls.md), and [routines from other apps](docs/routines.md)
- [Telegram](docs/telegram.md), [Slack](docs/slack.md), [WhatsApp](docs/whatsapp.md), [Microsoft Teams](docs/teams.md), [Lark and Feishu](docs/lark.md), [SMS](docs/sms.md), [email](docs/mail.md), [notifications](docs/notifications.md) and [sharing](docs/sharing.md)
- [Backups](docs/backups.md) and [updates](docs/updates.md)

[All guides](docs/README.md) are in one list.

## Security

- Nanos run commands a model wrote, so it's for you and people you trust.
- Read [Security and known limits](docs/security.md) before you put it on a server, and [report holes privately](SECURITY.md).

## Help build it

Nanocrew is written in Rust with [Laravel for Rust](https://github.com/laravel/rust), and React. [CONTRIBUTING.md](CONTRIBUTING.md) says how to report a bug or send a change.

## License

[Apache 2.0](LICENSE). Code from other projects is listed in [NOTICE](NOTICE).
