# Nanocrew

Self-hosted AI teammates, written in Rust. Each one is a **nano**: it has a job, a memory, and its own computer.

Nanocrew is a small project inspired by [Rakazo](https://github.com/elie222/rakazo), built with [Laravel for Rust](https://github.com/laravel/rust). It's early, so expect rough edges.

## What works

- Create nanos and chat with them, with replies streaming in live
- Each nano runs commands in its own Docker container, and its files persist
- Nanos ask before running a command, unless you turn that off for one you trust
- Nanos remember facts between chats, and you can edit what they remember
- A nano keeps working if you close the tab

Not built yet: scheduled routines, MCP, browser control, and chats with several nanos.

## Run it

You need [Rust](https://rustup.rs), Node 24, Docker, and an [Anthropic API key](https://platform.claude.com).

```sh
git clone https://github.com/timborovkov/nanocrew && cd nanocrew
npm ci && npm run build
cp .env.example .env
```

Put your key in `.env` as `ANTHROPIC_API_KEY`, then:

```sh
cargo run -- key:generate
cargo run -- migrate
cargo run -- serve
```

Open <http://localhost:8000> and sign up. The first account owns the install, and sign-up closes after that.

To use another model or provider, change `AI_PROVIDER` in `.env`. The [AI docs](https://laravel.com/rust/docs/ai) list the options.

## Security

Nanos run commands a model wrote, so treat this as software for you and people you trust.

- Containers start with no network, no Linux capabilities, and memory, CPU and process limits. `SANDBOX_NETWORK=bridge` gives them internet access, which also lets them reach other machines on your network.
- Containers share your machine's kernel. They aren't as strong a boundary as a virtual machine.
- Nanocrew controls Docker, which is effectively root on the machine it runs on. Don't expose it to the internet without HTTPS in front.

## Develop

```sh
npm run hooks   # install the git hooks, once
npm run dev:server
npm run dev:vite
```

| Check | Command |
| --- | --- |
| Rust format and lint | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` |
| Tests | `cargo test`, or `cargo test -- --include-ignored` to include real containers |
| Frontend format, lint and types | `npm run check` |
| Dependency licences and advisories | `cargo deny check` |

CI runs all of these, and `main` only takes pull requests that pass.

## License

[MIT](LICENSE)
