# Settings in `.env`

Most settings are in the app. The ones below are for whoever runs the install. They go in a file called `.env` beside `compose.yaml`, one per line, like `NANOCREW_PORT=8080`. It can hold secrets, so run `chmod 600 .env` once, and only you can read it.

After you change it, run:

```sh
docker compose up --detach --wait
```

On Railway, set them as [variables of the service](railway.md) instead. There, `APP_URL` and `TRUSTED_PROXIES` fit by themselves. From source, restart the server.

You need none of them on your own computer. On a server, start with `APP_URL`, `SIGN_UP_CODE` and `COMPOSE_PROFILES`, as in [the guide](server.md).

## Every setting

The last three groups only matter when something in them is different at yours.

| Setting                      | Without it                             | What it does                                                                                                                                                                                     |
| ---------------------------- | -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Who gets in**              |                                        |                                                                                                                                                                                                  |
| `APP_URL`                    | `http://localhost:8000`                | The address people open, without anything after the domain. Webhooks and [passkeys](using.md#logging-in) use it, services bring you back to it, and with `https://` the login cookie stays safe. |
| `SIGN_UP_CODE`               | none                                   | What the first person has to enter to sign up. Needed when `APP_URL` starts with `https://`.                                                                                                     |
| `ALLOW_REGISTRATION`         | `false`                                | `true` lets anyone who finds the page sign up. You don't need it to [invite people](sharing.md).                                                                                                 |
| `TRUSTED_PROXIES`            | the Caddy that comes with it           | The [proxies in front](server.md#your-own-proxy), as addresses or networks separated by commas. `*` trusts whoever calls, for when only a proxy can.                                             |
| **Models**                   |                                        |                                                                                                                                                                                                  |
| `AI_PROVIDER`                | the provider you have a key for        | The provider of a [model for the whole server](models.md#a-model-for-the-whole-server), like `anthropic`. Only needed with keys for several. You can also connect one in the app.                |
| `ANTHROPIC_API_KEY`          | none                                   | The key for that, at Anthropic. Other providers have [settings of their own](https://laravel.com/rust/docs/ai).                                                                                  |
| `ANTHROPIC_MODEL`            | the provider's usual one               | Which model that is.                                                                                                                                                                             |
| `SHARE_SERVER_MODEL`         | `false`                                | `true` lets everyone on the install use that model, at your cost.                                                                                                                                |
| `MODEL_LIST_URL`             | `https://models.dev/api.json`          | The public list that says what models [cost](costs.md), how much they can read and which can look at pictures. `off` never asks for it.                                                          |
| **Nanos' computers**         |                                        |                                                                                                                                                                                                  |
| `SANDBOX_IMAGE`              | `ghcr.io/timborovkov/nanocrew-desktop` | [What's installed](computers.md) on each nano's computer, and [how it stays up to date](computers.md#keep-the-image-up-to-date).                                                                 |
| `SANDBOX_NETWORK`            | `none` here, `bridge` at a provider    | The Docker network they're on. `none` keeps them offline, `bridge` gives them [internet access](computers.md#internet-access).                                                                   |
| `SANDBOX_MEMORY`             | `4g`                                   | The most memory each may use. None of it is set aside. A browser needs `1g`, a desktop at least `1536m`.                                                                                         |
| `SANDBOX_CPUS`               | `1`                                    | Processors for each.                                                                                                                                                                             |
| `SANDBOX_PROCESSES`          | `512`                                  | How many processes and threads each may have at once. One browser takes about 150.                                                                                                               |
| `SANDBOX_COMMAND_TIMEOUT`    | `60`                                   | How many seconds a nano waits for a command before it goes on in the background.                                                                                                                 |
| `SUBAGENTS_AT_ONCE`          | `4`                                    | How many [subagents](using.md#several-nanos) of one nano work at the same time. More wait in line.                                                                                               |
| `MODEL_RETRY_PAUSE`          | `2`                                    | How many seconds a nano waits before it asks a model again that [didn't answer](models.md#when-a-model-doesnt-answer). It waits longer each time.                                                |
| `RAILWAY_SANDBOX_TOKEN`      | none                                   | A project token, so that computers run [on Railway](railway.md). Until someone chooses a place in the app, this decides.                                                                         |
| `RAILWAY_PREPARED_DISKS`     | `true`                                 | `false` has every new computer on Railway download the image, instead of [starting from a disk](railway.md#how-computers-start-fast) that has it.                                                |
| **Email**                    |                                        |                                                                                                                                                                                                  |
| `MAIL_MAILER`                | none                                   | `resend` sends [invites by email](sharing.md#send-invites-by-email). Without it, Nanocrew sends no email, and you pass invite links on yourself.                                                 |
| `RESEND_API_KEY`             | none                                   | The key for that.                                                                                                                                                                                |
| `MAIL_FROM_ADDRESS`          | `hello@example.com`                    | Who the email is from.                                                                                                                                                                           |
| `MAIL_FROM_NAME`             | `Nanocrew`                             | The name beside it.                                                                                                                                                                              |
| **Docker Compose**           |                                        |                                                                                                                                                                                                  |
| `COMPOSE_PROFILES`           | none                                   | What else to start: `https` for Caddy, `search` for [your own web search](web-search.md#your-own-searxng), or `https,search`.                                                                    |
| `NANOCREW_PORT`              | `8000`                                 | The port on `127.0.0.1`.                                                                                                                                                                         |
| `NANOCREW_VERSION`           | `latest`                               | The version of Nanocrew to download, like `0.1.0`. [Update](updates.md) says when that helps.                                                                                                    |
| `DOCKER_SOCKET`              | `/var/run/docker.sock`                 | Where Docker's socket is. Rootless Docker has it elsewhere. `docker context inspect` says where.                                                                                                 |
| `COMPOSE_FILE`               | `compose.yaml`                         | `compose.yaml:compose.build.yaml` uses the image you built, together with `COMPOSE_PATH_SEPARATOR=:`.                                                                                            |
| **Your own network**         |                                        |                                                                                                                                                                                                  |
| `CONNECTIONS_ON_OWN_NETWORK` | `false`                                | `true` lets the first account connect services on your own network. Otherwise they have to be on the internet.                                                                                   |
| `GITHUB_API_URL`             | `https://api.github.com`               | Where skills from GitHub are read. Only change it to use a mirror you trust.                                                                                                                     |
| `GITHUB_RAW_URL`             | `https://raw.githubusercontent.com`    | The same, for their files.                                                                                                                                                                       |
| `TELEGRAM_API_URL`           | `https://api.telegram.org`             | Where Telegram's bot API is. Only change it if you run your own.                                                                                                                                 |
| **Rarely needed**            |                                        |                                                                                                                                                                                                  |
| `APP_KEY`                    | made on the first start                | The key that saved API keys are encrypted with. Nanocrew keeps the one it makes with its data. If you change it, [saved keys are lost](security.md#keys-and-sign-ins).                           |
| `LOG_LEVEL`                  | `info`                                 | How much goes in the log.                                                                                                                                                                        |

From source, [`.env.example`](../.env.example) has the rest, such as the address of the database. Those belong to [the framework](https://laravel.com/rust/docs/configuration), and the containers set them for you.
