# Nanocrew

Self-hosted AI teammates, written in Rust. Each one is a **nano**: it has a job, a memory, and its own computer.

Nanocrew is built with [Laravel for Rust](https://github.com/laravel/rust). It's early, so expect rough edges.

## What works

- Create nanos and chat with them, with replies streaming in live
- Each nano runs commands in its own Docker container, and its files persist
- See what's on a nano's computer: browse, preview, upload, download and delete its files, or stop and reset it
- Nanos can browse the web in their own container, once you [turn that on](#give-nanos-a-browser)
- Nanos ask before they run a command, change a file or use the web. You can let a model check instead, turn asking off, and always allow, always ask about or block a tool or a site
- Once a nano has read something from outside, such as a web page or a file, what it saves to memory and the routines it sets up are checked first
- Nanos remember facts between chats, on their own or shared by the whole crew, and you can edit what they remember
- Archive a nano you don't need now, and restore it later with everything it had
- A nano keeps working if you close the tab, and picks up again if the server restarts
- Send more messages while it works and it reads them at its next step, or stop it
- Give a nano routines: work it does on a schedule, or when another app calls a webhook. Set them up yourself or ask in the chat
- Send files. They go into the nano's workspace, and the model sees images
- Connect Anthropic, OpenAI, OpenRouter, Gemini, xAI or an OpenAI-compatible server such as Ollama, and pick a model for each nano
- Connect other services through MCP servers, such as GitHub, Linear and Notion. Choose which nanos may use them, and when they ask you first
- Write to your nanos from [Telegram](#telegram), with files, and answer what they ask there
- Get notified in your browser or in Telegram when a nano needs you, finishes something long, or a routine reports. Each nano has its own setting

Not built yet: chats with several nanos.

## Run it

You need [Rust](https://rustup.rs), [Bun 1.5](https://bun.com), Docker, and an API key for a model provider or a server such as [Ollama](https://ollama.com).

```sh
git clone https://github.com/timborovkov/nanocrew && cd nanocrew
bun install && bun run build
cp .env.example .env
```

Then:

```sh
cargo run -- key:generate
cargo run -- migrate
cargo run -- serve
```

Open <http://localhost:8000> and sign up. The first account owns the install, and sign-up closes after that.

Connect a model in Settings, under Models. For a default that everyone on the install can use, put a key in `.env` as `ANTHROPIC_API_KEY`, or change `AI_PROVIDER`. The [AI docs](https://laravel.com/rust/docs/ai) list the options.

### Behind a reverse proxy

If nginx, Caddy or a load balancer sits in front, set `TRUSTED_PROXIES` in `.env` to its address or network, like `127.0.0.1` or `10.0.0.0/8`, with commas between several. Without it, everyone seems to come from the same address, so one person guessing webhook keys counts for all who guess. List only your own proxies, because Nanocrew believes what they say about where a request comes from. `*` trusts whatever connects, so use it only if nothing else can reach the port.

### Update it

Only one server can use a database at a time. A new one waits up to 30 seconds for the old one to stop, and then refuses to start. Commands like `migrate` work beside a running server.

### Telegram

Whoever has the first account sets it up in Settings, under Messaging, with a token from Telegram's @BotFather. Everyone on the install then links their own Telegram account there with a code.

The server asks Telegram for messages, so it needs no public address. If it has one, and `APP_URL` starts with `https://`, Telegram can call it instead. Use a bot for one install only.

### Notifications

Browsers only allow these over HTTPS or on `localhost`. Turn them on in Settings, under Notifications, in each browser that should get them.

### Give nanos a browser

The standard image has no browser, and no network to browse. Build the one that does:

```sh
docker build --tag nanocrew-browser docker/browser
```

Then set these in `.env` and restart.

```sh
SANDBOX_IMAGE=nanocrew-browser
SANDBOX_NETWORK=bridge
SANDBOX_MEMORY=1g
```

Rebuild it now and then with `--pull --no-cache` added, to get security updates for the browser. Nanos move to the new image the next time they use their computer.

A computer is replaced when its image or settings change, and once after upgrading to this version. Files in `/workspace` are kept, but anything a nano installed elsewhere is lost.

Memories saved before this version aren't marked as unchecked, even if a nano saved them after reading something from outside. Look through shared memory once after upgrading, because all your nanos read it.

Known limit: a page can lay an invisible frame from another site over its own button, so a click you approve on one site could land on the other.

## Security

Nanos run commands a model wrote, so treat this as software for you and people you trust.

- Containers start with no network, no Linux capabilities, and memory, CPU and process limits. `SANDBOX_NETWORK=bridge` gives them internet access. A nano can then also reach the machine it runs on, everything on its private network and, on a cloud server, the metadata address `169.254.169.254`, which can hand out the server's credentials. Block those with firewall rules on the host, in Docker's `DOCKER-USER` chain and in `INPUT`, before you turn this on somewhere that matters.
- Web pages are written by strangers, and one may try to talk a nano into something. Pages reach the model marked as untrusted, but that isn't a guarantee, so think twice before letting a nano with internet access work without asking. On Never ask, what it saves to memory and the routines it sets up aren't checked either, so a page could plant something there for later chats and, through shared memory, for your other nanos. Such memories are marked on the Memory page, and such routines in their panel, until you keep, edit or delete them.
- On Auto a model decides, and it can be wrong. It asks you when it isn't sure, fails or takes too long.
- Blocking a site covers the sites under it too. The nano's browser can't reach it at all, not even through a redirect or a picture on another page. When you change which sites are blocked, a nano's browser restarts the next time it's used. That closes its page and signs it out of the sites it was signed in to. A command can still reach it when the container has internet access.
- The browser runs without Chromium's own sandbox, which needs privileges the containers never get. It runs as its own user, and the container is what holds it.
- Connected services can read what a nano sends them, and what they send back is written by others. It's marked as untrusted, like web pages. A tool that's new or that changed asks you again, whatever you allowed before. What tools say about themselves is written by others too, so read it on the connection's page. Until you've looked at a tool as it is now, a nano that has it also asks before it saves to memory or sets up a routine on Ask, and the checking model looks at it on Auto.
- Connections only go to addresses on the internet. To let the first account use a server on your own network, set `CONNECTIONS_ON_OWN_NETWORK=true` in `.env`.
- Signing in to a service sends you back to `APP_URL`, so set that to the address you open Nanocrew at.
- What you and your nanos write in Telegram goes through Telegram's servers, where it isn't end-to-end encrypted. Whoever can open your Telegram can write to your nanos and answer their questions, so lock it and unlink it if you lose a device. What you forward there counts as a stranger's words. Files you send yourself count as yours, so say so or forward them if they aren't.
- Notifications in a browser go through its maker's push service, encrypted so only your browser can read them.
- Containers share your machine's kernel. They aren't as strong a boundary as a virtual machine.
- Saved API keys and sign-ins are encrypted with `APP_KEY`. If you change it, everyone has to enter theirs again, and turn on notifications again.
- Only the first account can connect a model server on Nanocrew's own network, such as Ollama on localhost. Others need a public `https://` address.
- Nanocrew controls Docker, which is effectively root on the machine it runs on. Don't expose it to the internet without HTTPS in front.

## Develop

```sh
bun run hooks   # install the git hooks, once
bun run dev
```

| Check                              | Command                                                                                                     |
| ---------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| Rust format and lint               | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`                                            |
| Rust tests                         | `cargo test`, or `cargo test -- --include-ignored` to include real containers, with the browser image built |
| Everything in the frontend         | `bun run verify`                                                                                            |
| Dependency licences and advisories | `cargo deny check`, `bun audit`                                                                             |

The frontend checks include [React Doctor](https://react.doctor), which has to report nothing at all. CI runs all of these, and `main` only takes pull requests that pass.

## License

[Apache 2.0](LICENSE). Code from other projects is listed in [NOTICE](NOTICE).
