# Have a coding agent do the coding

In Settings, under Coding, you get a computer for coding agents. It's yours alone, apart from your nanos' computers, and it stays signed in. Codex also makes [pictures on a ChatGPT plan](models.md#pictures-on-a-chatgpt-plan) there. All your nanos can then hand their coding to these:

| Agent        | What you need                              |
| ------------ | ------------------------------------------ |
| Claude Code  | An account with Anthropic that includes it |
| Codex        | A ChatGPT plan that includes it            |
| Grok Build   | An account with xAI that includes it       |
| Mistral Vibe | An account with Mistral                    |

They also need computers with [internet access](computers.md#internet-access). At a provider they have it. On your own machine, whoever runs Nanocrew turns it on for all computers at once, so read what that means first.

## Sign in

1. Press **Sign in** beside an agent. The first time, the computer starts and gets that agent, which takes a moment.
2. Open the link in the terminal, and sign in there. In Mistral Vibe, choose **Sign in with a device code** to get one.
3. The terminal or the page shows a code. Enter it where the other one asks for it.
4. Close the terminal. The page then says that you're signed in.

For Codex, OpenAI only takes such codes once you turned them on in ChatGPT's security settings. In a company's workspace, its admin does that.

Nanocrew never gets your password or the code. It only asks each agent whether it's signed in.

## Say where they work

A code workplace is a repository on GitHub that nanos can have an agent work in. The easiest way to get one is to ask a nano in its own chat, such as “I want Codex to work in our web shop.” It finds the repository, and shows you all of the new workplace on a card before anything is saved. It can also list, change and delete them for you, and you say yes to each change, in every [mode](using.md).

Or press **New code workplace** on the same page:

- **Name:** what you and your nanos call it.
- **Who works there:** the agent. To use two of them for one repository, make two code workplaces.
- **Repository:** search the ones your GitHub account has, once you [connected it with a token](connections.md#github). For any other, such as an open-source project, type its full name or paste its address.
- **Branch to start from:** without one, it's the repository's default.
- **What nanos should know:** what's in it, and when to use it. They read this in every chat.
- **Who may use it:** all your nanos, unless you pick some.
- **Ask me each time:** on by default. You see each task and say yes before the agent starts, in every [mode](using.md). With it off, nanos only ask once they've read something from outside, and on Never ask they don't then either.
- **Follow pull requests:** off by default. With it on, your nano has the agent fix what's in the way of the pull requests it opened, and tells you when one is ready to merge. [How that goes](#follow-pull-requests)

Through Composio, nanos can use GitHub, but agents can't, and you type the repository yourself. So for a private repository, or to have it push and open pull requests, [connect GitHub](connections.md#github), let those nanos use it, and turn on **Sign in git and gh with this token**. The agent then gets that token while it works. The token's permissions say what it may do on GitHub.

## Hand over something

Ask a nano in its own chat, such as “Have the login in the shop fixed, and a pull request opened.” The nano writes the task and ends its turn. Say what the agent may change, what has to stay as it is, and how you'll know that it's done, and the nano passes that on. The chat [shows what the agent does](#see-what-an-agent-does), and once it's over, the nano tells you how it went. Ask for changes, and the agent goes on in the same session.

- Each session has a copy of the repository and a branch of its own, so several don't get in each other's way. The agent commits there, pushes that branch and opens a pull request. If you don't want one, say so. It never merges or pushes to another branch by itself.
- The pull request gets [a card in the chat](using.md#pull-requests).
- **Stop** at the message box ends the nano's work and all agents it sent off. To end only one, [stop it on its line](#stop-one-agent).
- Several can work at once, and more [wait in line](#how-many-at-once-and-how-often). Each works for up to six hours.
- A session stays with its agent. After you pick another one for a code workplace, nanos start new sessions there.
- A session's files are deleted two weeks after it last worked, once a new one starts. What was pushed stays on GitHub.
- It works in a nano's own chat, not in groups, routines or subagents.
- It counts towards your plan or account with the agent's company, not towards [what you may spend](costs.md) in Nanocrew.

### See what an agent does

Agents that your nano sends off have a card in the chat. At its top are the code workplace they're in and its repository, which lead to your code workplaces in Settings. Below that, each agent has a line with its logo: what it works on, which agent it is, what it does right now and for how long. The line stays once the work is over. It says how that went and links to the pull request.

Click the line, and a panel opens beside the chat with the task and each step: what the agent said, the commands it ran, and the files it read and changed. What it's asked later, and what it does then, comes below.

- Steps come a few seconds after they happen.
- Mistral Vibe doesn't show its steps. Its line says that it's working and for how long, and the panel gets what it says at the end.
- Only you see the line, the task and the steps. Others in your space don't, and neither do nanos that work for them.
- Your nano doesn't read the steps either, only what the agent says at the end.
- The panel keeps an agent's last 500 steps, and deletes them 30 days after it last worked. The line and the task stay.
- If the GitHub token shows up in a step, it's left out.

### How many at once, and how often

These limits keep your computer usable, and keep a nano and an agent from going on forever at your cost:

- **At once:** for each person, three agents work at the same time, over all their nanos, because they share that person's one computer. Whoever runs Nanocrew can [change that](configure.md) with `CODING_AGENTS_AT_ONCE`.
- **In line:** what there's no room for waits and starts by itself, first come, first served. Its line in the chat says so, and you can [stop it there](#stop-one-agent). It also waits through a restart. While your nano is at its [spending limit](costs.md), what it has in line waits longer and others go first.
- **Rounds for each task:** a nano can send an agent off five times for the same task. Then it tells you how far it is, and goes on when you write again.
- **New tasks:** it can have agents work on 30 tasks until you write again.

If you change or delete the code workplace while something waits, that doesn't start, and your nano tells you. After [restoring a backup](backups.md), what waited is stopped, because it may have been done since.

### Stop one agent

The square on an agent's line, or at the top of its panel, stops only that one, also while it waits in line. Its nano and the other agents go on. What it did so far stays, and a pull request it opened stays open.

Your nano doesn't write to you about that, but it knows with your next message. To have the agent go on, ask your nano.

### Comment on what it changed

Open **See changes** on the pull request's card, comment on the lines and send all of it to your nano at once. It sends the agent back to its session with your comments. [How to comment on lines](using.md#comment-on-changed-lines)

That counts as one of the [rounds for that task](#how-many-at-once-and-how-often), and asks you first if the code workplace does.

### Follow pull requests

With **Follow pull requests** on, you don't have to watch the pull requests an agent opens there. The nano that sent the agent off sends it back, in the same session, when:

- GitHub Actions fails.
- It has conflicts with the branch it goes into.
- A reviewer asks for changes. That only counts in a review, not in a comment, and only from someone who may write to the repository.

Once nothing is in the way any more, the nano tells you that it's ready to merge. It says so once, and again only after the agent worked on it once more. It never merges by itself.

- It tries up to three times in a row, whatever is in the way. If that isn't enough, the nano tells you and waits for you. The count starts again once checks pass, there are no conflicts and nobody asks for changes any more.
- Each try counts as one of the five [rounds for that task](#how-many-at-once-and-how-often), and towards your plan with the agent's company.
- With **Ask me each time** on, or in the mode Ask, you still say yes before each try. On Auto, a model checks it first.
- It's for pull requests that agents open or work on after you turned it on, not for those a nano opened itself.
- **Stop** in the chat, or pausing your nanos, ends it for the pull requests there are. It starts again once an agent works on one again.
- Ready means that GitHub would let it be merged now. So a draft isn't, nor one that still needs an approval or has another check that fails. The nano doesn't send the agent off for those.
- What a reviewer wrote counts as [content from outside](security.md#when-nanos-ask-you), so your nano doesn't read it. The agent does, and is told to do only what's about that pull request.
- Nanocrew has to see all that, so [connect GitHub](connections.md#github) with a token that may read pull requests and Actions, and let that nano use it. If GitHub doesn't say whether a reviewer may write there, their review leads to nothing, and the nano doesn't call the pull request ready.

## Use its terminal

**Terminal** opens a shell there. It works like [one on a nano's computer](computers.md#a-terminal): what you start ends when you close it, or when you type nothing for 30 minutes.

An agent that has become too old may stop working. Update it there:

| Agent        | Command                                                              |
| ------------ | -------------------------------------------------------------------- |
| Claude Code  | `claude update`                                                      |
| Codex        | `npm install --global @openai/codex@latest`                          |
| Grok Build   | `npm install --global @xai-official/grok@latest`                     |
| Mistral Vibe | `~/.local/share/mistral-vibe/bin/pip install --upgrade mistral-vibe` |

## Sign out

Run `claude auth logout`, `codex logout`, `grok logout` or `vibe logout` in the terminal. **Delete** removes the computer and everything on it, but doesn't end a sign-in at its company by itself.

## Good to know

- Nobody else can use it, also in a shared space, and no nano can run anything there or read its files. **Known limit:** whoever runs the server can get into every computer on it.
- All your agents share this computer. Code that one of them runs there can read the sign-ins of all of them, because it's the same user. They also do everything without asking, because nobody is there to answer them. So only have them work on code you trust.
- They get none of the apps you connected to your accounts, so no nano can reach those through them. MCP servers aren't started either, neither those in a repository nor those you add to an agent's own settings there.
- Its files aren't in [backups](backups.md). When you switch [where computers run](places.md), sign in again there.
- Changing your password in Nanocrew closes its terminal elsewhere, but doesn't sign the agents out.
