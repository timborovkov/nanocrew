# Help build Nanocrew

Bug reports, ideas and changes are welcome. Nanocrew is early, so please open an issue before you start on something large. Then nobody builds what won't fit. Be kind to each other. We close or remove what isn't.

## Report a bug

[Open an issue](https://github.com/timborovkov/nanocrew/issues/new/choose). Say what happened, in your own words. A picture or a bit of the log helps, but send it without if you don't have one, and we'll ask if we need more. Take out keys, names and addresses first.

In the app, Settings, under General, has the version and a link to the same form.

If it's a hole that could hurt someone, don't open an issue. [SECURITY.md](SECURITY.md) says how to tell us.

## Suggest an idea

[Open an issue](https://github.com/timborovkov/nanocrew/issues/new/choose) and pick "An idea". Say what you want to do and what's in the way today. How it could work can wait.

## Change something

1. Fork the repository, and [set it up](docs/development.md).
2. Run `bun run hooks` once.
3. Read [AGENTS.md](AGENTS.md), and the rules it names for the part you change. They count for people and for coding agents. For a screen, read [DESIGN.md](DESIGN.md) too.
4. Make the change on a branch, and [check it](docs/development.md#check-it).
5. Open a pull request against `main`.

## What a good pull request looks like

- **One thing.** Two fixes are two pull requests.
- **A test that fails without the change.** Take the change out once and see it fail.
- **Pictures of a screen** that changed, at 1280 and 390 px, in light and dark, with realistic content.
- **The guides say the same as the code.** If a setting, a limit or a text changed, so does its guide in `docs/`.
- **A line in the changelog,** if people who use Nanocrew will notice the change. Put it in [CHANGELOG.md](CHANGELOG.md) under "Unreleased", in the group it fits: new, changed, fixed or security. Say what's different for them, not how it's built. A bug that no release had needs no line.
- **Every check passes.** Don't turn a rule off to get there.
- **A few plain sentences** on what's different for whoever uses it, and why. Say what you couldn't test.

You can use a coding agent. You answer for what it wrote, so read it before you send it.

By sending a change you agree that it's under the [MIT](LICENSE) licence. If it has code from another project, add that to [NOTICE](NOTICE) with its licence.
