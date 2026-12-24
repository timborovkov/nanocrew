<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="resources/brand/logo-on-dark.svg">
    <img src="resources/brand/logo.svg" width="329" height="64" alt="Nanocrew">
  </picture>
</h1>

Self-hosted AI teammates. Each one is a **nano**: it has a job, a memory and its own computer, and you work with it in a chat, on your own server, with the model you choose.

<picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/page-dark.webp">
    <img src="docs/images/page-light.webp" alt="A page about a coffee roaster's costs in November, with a chart. Beside it is the chat with Ledger, the nano that made it." width="1280">
</picture>

It's early, so expect rough edges. There's no release yet, so for now you build it yourself.

## What nanos can do

- **Work on a computer of their own:** run commands, make files such as spreadsheets and slides, and use a browser that you can watch and take over
- **Search the web** and read pages, without a key. Searches go to Keenable, or to [a service you choose](docs/web-search.md)
- **Ask you first** before they do something that matters. You decide what that is
- **Remember** what they learn, and follow skills: steps for a kind of task that you or they wrote
- **Work together:** in group chats, by asking each other, and by splitting work up
- **Work by themselves** in routines: on a schedule, or when another app or GitHub calls
- **Make artifacts:** documents, code, drawings and dashboards that open beside the chat, or a small CRM or expense tracker you work in
- **Use your other services,** such as Google Calendar, Slack, GitHub and Notion
- **Reach you** in Telegram or with a notification

Use a model from Anthropic, OpenAI, OpenRouter, Gemini or xAI, one of your own with Ollama, or your ChatGPT plan. Share a space with others, who keep their own keys.

## Try it

You need [Docker](https://docs.docker.com/get-started/get-docker/) with Compose 2.24 or newer, 4 GB of free memory and 10 GB of disk space. The first start takes about 10 minutes on four cores. On Windows, use [WSL](https://docs.docker.com/desktop/features/wsl/).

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
- [Web search](docs/web-search.md), and [routines from other apps](docs/routines.md)
- [Telegram](docs/telegram.md), [notifications](docs/notifications.md) and [sharing](docs/sharing.md)
- [Backups](docs/backups.md) and [updates](docs/updates.md)

[All guides](docs/README.md) are in one list.

## Security

- Nanos run commands a model wrote, so it's for you and people you trust.
- Read [Security and known limits](docs/security.md) before you put it on a server, and [report holes privately](SECURITY.md).

## Help build it

Nanocrew is written in Rust with [Laravel for Rust](https://github.com/laravel/rust), and React. [CONTRIBUTING.md](CONTRIBUTING.md) says how to report a bug or send a change.

## License

[Apache 2.0](LICENSE). Code from other projects is listed in [NOTICE](NOTICE).
