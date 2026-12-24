# Security

## Report a hole

Please don't open a public issue or pull request for it.

Use GitHub's private reporting: open [the Security tab](https://github.com/timborovkov/nanocrew/security) and choose **Report a vulnerability**. Only the maintainers can read it.

If you don't see that button, [open an issue](https://github.com/timborovkov/nanocrew/issues/new) that only says you'd like to report a hole in private, and nothing about the hole. We'll answer there with a way to do that.

It helps to know:

- what someone could do with it, and what they need for that
- the steps to see it, on an install of your own
- the commit you tried it on (`git rev-parse HEAD`)

Only try it on your own install, and never with other people's data. Please give us time to fix it before you write about it.

## What's supported

There's no release yet. Fixes go into the `main` branch, and nothing older gets them. So [update](docs/updates.md) before you report something.

## What we know already

[Security and known limits](docs/security.md) says what Nanocrew protects and what it doesn't. It isn't a hole that Nanocrew controls Docker, or that a model can be talked into something. It is one if a nano gets past a question, a block or its container, or if someone sees what isn't theirs.
