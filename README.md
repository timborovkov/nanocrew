# Nanocrew

Self-hosted AI teammates, written in Rust. Each one is a **nano**: it has a job, a memory, and its own computer.

Nanocrew is based on [Rakazo](https://github.com/elie222/rakazo) and built with [Laravel for Rust](https://github.com/laravel/rust). It's early, so expect rough edges.

## What works

- Create nanos and chat with them, with replies streaming in live
- Each nano runs commands in its own Docker container, and its files persist
- Nanos ask before running a command, unless you turn that off for one you trust
- Nanos remember facts between chats, on their own or shared by the whole crew, and you can edit what they remember
- Archive a nano you don't need now, and restore it later with everything it had
- A nano keeps working if you close the tab, and picks up again if the server restarts
- Send more messages while it works and it reads them at its next step, or stop it
- Send files. They go into the nano's workspace, and the model sees images
- Connect Anthropic, OpenAI, OpenRouter, Gemini, xAI or an OpenAI-compatible server such as Ollama, and pick a model for each nano

Not built yet: scheduled routines, MCP, browser control, and chats with several nanos.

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

## Security

Nanos run commands a model wrote, so treat this as software for you and people you trust.

- Containers start with no network, no Linux capabilities, and memory, CPU and process limits. `SANDBOX_NETWORK=bridge` gives them internet access, which also lets them reach other machines on your network.
- Containers share your machine's kernel. They aren't as strong a boundary as a virtual machine.
- Saved API keys are encrypted with `APP_KEY`. If you change it, everyone has to enter theirs again.
- Only the first account can connect a model server on Nanocrew's own network, such as Ollama on localhost. Others need a public `https://` address.
- Nanocrew controls Docker, which is effectively root on the machine it runs on. Don't expose it to the internet without HTTPS in front.

## Develop

```sh
bun run hooks   # install the git hooks, once
bun run dev
```

| Check                              | Command                                                                       |
| ---------------------------------- | ----------------------------------------------------------------------------- |
| Rust format and lint               | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`              |
| Rust tests                         | `cargo test`, or `cargo test -- --include-ignored` to include real containers |
| Everything in the frontend         | `bun run verify`                                                              |
| Dependency licences and advisories | `cargo deny check`, `bun audit`                                               |

The frontend checks include [React Doctor](https://react.doctor), which has to report nothing at all. CI runs all of these, and `main` only takes pull requests that pass.

## License

[Apache 2.0](LICENSE). Parts are adapted from Rakazo, see [NOTICE](NOTICE).
