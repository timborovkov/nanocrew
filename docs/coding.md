# Have Claude Code do the coding

In Settings, under Apps > Coding, you get a computer for Claude Code. It's yours alone, apart from your nanos' computers, and it stays signed in. All your nanos can then hand it their coding.

You need an account with Anthropic that includes Claude Code, and computers with [internet access](computers.md#internet-access). At a provider they have it. On your own machine, whoever runs Nanocrew turns it on for all computers at once, so read what that means first.

## Sign in

1. Press **Sign in**. The first time, the computer starts and gets Claude Code, which takes a moment.
2. Press the link in the terminal, open it, and sign in at Anthropic.
3. If the page shows a code, paste it into the terminal.
4. Close the terminal. The page then says that you're signed in.

Nanocrew never gets your password or the code. It only asks Claude Code whether it's signed in.

## Say where it works

A workplace is a repository on GitHub that nanos can have Claude Code work in. Press **New workplace** on the same page:

- **Name:** what you and your nanos call it.
- **Repository** and **branch to start from.** Without a branch, it's the repository's default.
- **What nanos should know:** what's in it, and when to use it. They read this in every chat.
- **Who may use it:** all your nanos, or the ones you pick.
- **Ask me each time:** on by default. You see each task and say yes before Claude Code starts, in every [mode](using.md). With it off, nanos only ask once they've read something from outside, and on Never ask they don't then either.

For a private repository, or to have it push and open pull requests, [connect GitHub](connections.md#github), let those nanos use it, and turn on **Sign in git and gh with this token**. Claude Code then gets that token while it works. The token's permissions say what it may do on GitHub.

## Hand it something

Ask a nano in its own chat, such as “Have Claude Code fix the login in the shop, and open a pull request.” The nano writes the task and ends its turn. The chat shows what Claude Code works on, and once it's over, the nano tells you how it went. Ask for changes, and it goes on in the same session.

- Each session has a copy of the repository and a branch of its own, so several don't get in each other's way. Claude Code commits there, and only pushes if the task says so.
- **Stop** in the chat ends it too. What it did so far stays.
- For you, three can work at once, for up to six hours each. A nano can send it off five times, and then waits for a new message from you.
- A session's files are deleted two weeks after it last worked, once a new one starts. What was pushed stays on GitHub.
- It works in a nano's own chat, not in groups, routines or subagents.
- It counts towards your Claude plan, not towards [what you may spend](costs.md) in Nanocrew.

## Use its terminal

**Terminal** opens a shell there. It works like [one on a nano's computer](computers.md#a-terminal): what you start ends when you close it, or when you type nothing for 30 minutes.

## Good to know

- Nobody else can use it, also in a shared space, and no nano can run anything there or read its files. **Known limit:** whoever runs the server can get into every computer on it.
- Code that Claude Code runs there can read the sign-in, because it's the same user. It also does everything without asking, because nobody is there to answer it. So only have it work on code you trust.
- It gets none of the apps you connected to your Claude account, so no nano can reach those through it.
- To sign out, run `claude auth logout` in its terminal. **Delete** removes the computer and everything on it, but doesn't end the sign-in at Anthropic by itself.
- Its files aren't in [backups](backups.md). When you switch [where computers run](places.md), sign in again there.
- Changing your password in Nanocrew closes its terminal elsewhere, but doesn't sign Claude Code out.
