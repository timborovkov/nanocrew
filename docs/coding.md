# Sign in to Claude Code once

In Settings, under Apps > Coding, you get a computer for Claude Code. It's yours alone, apart from your nanos' computers, and it stays signed in.

You need an account with Anthropic that includes Claude Code, and computers with [internet access](computers.md#internet-access). At a provider they have it. On your own machine, whoever runs Nanocrew turns it on for all computers at once, so read what that means first.

## Sign in

1. Press **Sign in**. The first time, the computer starts and gets Claude Code, which takes a moment.
2. Press the link in the terminal, open it, and sign in at Anthropic.
3. If the page shows a code, paste it into the terminal.
4. Close the terminal. The page then says that you're signed in.

Nanocrew never gets your password or the code. It only asks Claude Code whether it's signed in.

## Use its terminal

**Terminal** opens a shell there. It works like [one on a nano's computer](computers.md#a-terminal): what you start ends when you close it, or when you type nothing for 30 minutes.

## Good to know

- Nobody else can use it, also in a shared space, and no nano can run anything there or read its files. **Known limit:** whoever runs the server can get into every computer on it.
- Code that Claude Code runs there can read the sign-in, because it's the same user. So only have it work on code you trust.
- To sign out, run `claude auth logout` in its terminal. **Delete** removes the computer and everything on it, but doesn't end the sign-in at Anthropic by itself.
- Its files aren't in [backups](backups.md). When you switch [where computers run](places.md), sign in again there.
- Changing your password in Nanocrew closes its terminal elsewhere, but doesn't sign Claude Code out.
