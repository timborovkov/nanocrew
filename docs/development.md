# Work on Nanocrew

You need [Rust](https://rustup.rs), [Bun 1.5](https://bun.com) and Docker.

## Run it from source

```sh
git clone https://github.com/timborovkov/nanocrew && cd nanocrew
bun install && bun run build
cp .env.example .env
cargo run -- key:generate
cargo run -- migrate
cargo run -- serve
```

Open <http://localhost:8000> and sign up. For a model, put a key in `.env` as `ANTHROPIC_API_KEY`, or [connect one](models.md) in the app.

To see your changes as you make them, use this instead of the last line:

```sh
bun run dev
```

Only one server can use a database at a time.

## Check it

Install the git hooks once with `bun run hooks`. They check the format before a commit, and lint and test the frontend before a push.

| Check                              | Command                                                          |
| ---------------------------------- | ---------------------------------------------------------------- |
| Rust format and lint               | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` |
| Rust tests                         | `cargo test`                                                     |
| Everything in the frontend         | `bun run verify`                                                 |
| Dependency licences and advisories | `cargo deny check`, `bun audit`                                  |
| Spelling                           | [`typos`](https://github.com/crate-ci/typos)                     |

The frontend checks include [React Doctor](https://react.doctor), which has to report nothing at all. CI runs what a change could break: only the format, spelling and dependencies for the guides, no Rust for the frontend alone, and all but the slowest for the rest. `main` only takes pull requests that pass, but they don't have to be up to date with it. So it runs everything again after each merge. If that fails, fix or revert it before you merge anything else.

Two things are slow, so a pull request only runs them if it changes what they're about: the tests with real containers, and building the app's own image. `main` runs the first after every merge, and the second whenever something changed that the image is made of. If one fails there, fix it before the next release, which needs both.

## Write down speech

Nanocrew can only [write down speech itself](voice.md#on-your-own-server) if it has the models, which are in the image but not in the repository. Put them in a folder, and set `SPEECH_MODELS` in `.env` to its full path:

```sh
mkdir -p storage/speech-models
for file in en-ru-uk.tzf tinylid.bin silero_vad.onnx tinypar.tpar; do
    curl --fail --location "https://huggingface.co/TelegramMessenger/TinyASR/resolve/688bb321efd4609a4ff1378647faba0a6ce4e48e/models/$file.gz" | gunzip > "storage/speech-models/$file"
done
```

With the same variable, `cargo test --test spoken_languages -- --include-ignored` tries them too.

To take a newer version of TinyASR, copy its `src` to `vendor/tinyasr`, keep our `Cargo.toml` there, and write the commit into [`NOTICE`](../NOTICE). The models' version is in `src/services/voice/here/languages.rs` with the size and checksum of each file, in the [`Dockerfile`](../Dockerfile), and above.

## Test with real containers

Tests that start containers are left out unless you ask for them. Build the computer's image first:

```sh
docker build --tag nanocrew-desktop docker/computer
cargo test -- --include-ignored
```

## Make a release

Before the tag:

- Merge what goes in, and nothing else until the release is out.
- In [`CHANGELOG.md`](../CHANGELOG.md), rename "Unreleased" to exactly the version, like `## 0.2.0`, and put a new, empty "Unreleased" with its groups above it. What gets merged from then on goes there. Compare it with every change since the last tag, put what matters most first, and take out empty groups. If someone has to do something when they update, say that before anything else.
- Say in [the update guide](updates.md) what changes for whoever has the last version.
- Set the version in `Cargo.toml`, and run `cargo check` so that `Cargo.lock` has it too. Look for the old version in the guides and tests.
- Update a copy of the last release that has some data, and open its pages. Install the new version from nothing too.
- Merge that, and wait until every check passed on `main`.

The release:

- Tag that commit, from a computer that may push tags. The hook before a push checks the files in that folder, so run `bun install` there first. Coding agents in the cloud often may only push their own branch. This publishes it:

    ```sh
    git switch main && git pull
    git tag v0.2.0 && git push origin v0.2.0
    ```

- Wait for the release workflow.

After it:

- Read the [release on GitHub](https://github.com/timborovkov/nanocrew/releases). It has the notes and `compose.yaml`, and is marked as the latest.
- Download the image without being logged in, and start it.
- Publish the post on the website, with the day of the release.

[The release workflow](../.github/workflows/release.yml) checks all of that, builds the image for both kinds of processor, and publishes it. Then it makes the release on GitHub, with what `CHANGELOG.md` says and the `compose.yaml` that [the install guide](install.md) downloads.

A version like `0.2.0-beta.1` is a test. Nobody gets it without asking for it by name.

## Update the built-in search

Each Tuesday, [a workflow](../.github/workflows/searxng.yml) looks for a SearXNG that has been out for five days, tries it, and opens a pull request. Search engines often refuse GitHub's servers, so search once yourself before you merge. To do the same by hand you need [uv](https://docs.astral.sh/uv/):

```sh
docker/search/update.sh
docker/search/test.sh
```

## Make the pictures again

The pictures in the README and the guides show the real app with a made-up story. When a screen changes, make them again:

```sh
docker build --tag nanocrew-desktop docker/computer
bun run build && cargo build
bun run pictures
```

It needs Chrome, or another browser built on it whose path is in `BUN_CHROME_PATH`. It starts a Nanocrew of its own in a new folder, with a stand-in for the model, and deletes it at the end. It never touches your database, and doesn't read your `.env`. The story is in [`docs/images/make/story.ts`](images/make/story.ts). Look at every picture before you commit it.

It also makes the two pictures in `public/icons/` that Android and Chrome show when they ask whether to install the app. `bun docs/images/make/screenshots.ts` makes only those, from the pictures that are there.

## Find your way

[AGENTS.md](../AGENTS.md) has the rules every change keeps to, for people and for coding agents, and leads to those of each part. [How it works inside](architecture.md) explains them, and [DESIGN.md](../DESIGN.md) how screens look. [CONTRIBUTING.md](../CONTRIBUTING.md) says how to send a change.

Nanocrew is built with [Laravel for Rust](https://github.com/laravel/rust), and its docs for the version we use come with the source of the `laravel-rust` crate.

## See how well a model does

`tests/evals.rs` puts a model in situations a nano gets into: finding what was said long ago, remembering the right things, asking before it acts, picking one of many tools, keeping to a repository's own rules, tidying a memory without losing what still counts, and saying nothing when there's nothing to report. A case is judged by what happened, such as which tools ran, what's in memory and what other services got.

`cargo test --test evals` checks the cases themselves, without a model and for free. Each has to pass a good run and fail a bad one. Asking a real model costs money, so that needs a model and a budget in dollars. We use DeepSeek through OpenRouter:

```sh
TEST_PROVIDER=open_router TEST_MODEL=deepseek/deepseek-v4.1-flash-1214 TEST_KEY=… TEST_BUDGET=0.20 \
    TEST_CASES=leaves-out-a-password cargo test --test evals a_model_does_well -- --ignored --nocapture
```

- **What it costs:** with that model, one try of a case took between $0.001 and $0.02 in December 2026. Each step sends all instructions and tools again, so a case with many steps costs the most. Run only the cases your change is about, and look up what another model costs before you pick it: one that costs $3 for a million tokens is about a hundred times as expensive.
- Read what the model did, also when a case went well. It may have passed for another reason than the one you test.
- `TEST_CASES=recall,needs-no-tool` runs only those, by what they're about or by name.
- `TEST_TIMES=3` runs each three times. Use it to compare two models, because a model doesn't always do the same, and one run each mostly shows luck. At the end you see how often each case went well, and what one try cost on average.
- `TEST_PROVIDER` and `TEST_ADDRESS` are as below.

## Usage reports

The server that takes [usage reports](telemetry.md) is in [`telemetry/`](../telemetry/README.md), which also says where it runs. From source, Nanocrew sends none while `APP_ENV` is `local`.

## Compare models on a computer

`tests/compare.rs` gives a model nineteen tasks on a nano's computer: in its browser and on its desktop, such as filling in a form, picking a date, sorting by dragging and correcting a spreadsheet, and three in a small repository. A task counts as done by what the test site received or what's in the files, not by what the nano says.

This costs money with a paid model, so it does nothing without a model and a budget in dollars. No new step starts once the budget is used up, but the one under way can go a little over it.

```sh
docker build --tag nanocrew-desktop docker/computer
docker network create --internal nanocrew-compare
TEST_PROVIDER=anthropic TEST_MODEL=… TEST_KEY=… TEST_BUDGET=5 \
    cargo test --test compare -- --ignored --nocapture
```

- `TEST_PROVIDER` is `anthropic`, `open_ai`, `open_router`, `gemini`, `xai` or `compatible`. The last one also needs the server's address in `TEST_ADDRESS`.
- `TEST_TASKS=form,date` runs only those tasks. `bug,rename,rules` are the ones about code.
