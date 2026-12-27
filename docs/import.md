# Import from another app

Bring your bots over from Grok Bot, OpenClaw, Hermes, or an assistant such as ChatGPT or Claude. You can also [bring in a nano that someone saved as a file](nano-files.md). Choose **Import** beside **New nano**, and then where they are now. You see every text that was found, and nothing is made before you press **Import**.

## From Grok Bot

1. **Ask one of your bots.** Copy the prompt and send it to any of your Grok Bots. It asks the other bots how they're set up, and writes everything into one `.zip`. The prompt tells it to change nothing and to leave out passwords and keys.
2. **Bring what it made.** Choose the `.zip` or the files in it, or paste the bot's whole reply. Up to 20 files, 10 MB each. If a bot was too long for one file, choose all its parts together.
3. **Choose what comes over.**

## From OpenClaw

1. **Save its routines.** OpenClaw keeps them in a database that Nanocrew doesn't read. Run `openclaw automations list --all --json > ~/.openclaw/automations.json` while OpenClaw is running, to write them into the folder. Older versions have them in `cron/jobs.json`, which works without this.
2. **Choose the `.openclaw` folder** in your home folder. It's hidden: on a Mac, press Cmd, Shift and the full stop in the window where you choose it.

Every agent becomes a nano, also one that works outside of `.openclaw`, if you choose the folder that has both. Its instructions are its `SOUL.md` and `AGENTS.md`, and its memory is `USER.md`, `MEMORY.md` and the newest 30 daily notes. Notes in folders inside `memory` stay behind, and you're told how many. Files you never changed are left out. OpenClaw's own profiles, such as `.openclaw-work`, work the same way. If an agent's instructions mention files a nano doesn't have, such as `HEARTBEAT.md`, you're told which.

## From Hermes

Choose the `.hermes` folder in your home folder. Every profile becomes a nano, with its `SOUL.md`, its memory, its routines, and the skills that didn't come with Hermes.

## From another Nanocrew

Choose the file, which ends in `.nano.json`. [Give a nano to someone else](nano-files.md) says how to make one and what's in it. You can choose several at once.

## Folders and backups

When you choose a folder, only the files with instructions, memory, skills and routines are sent. Your browser leaves everything else on your computer, such as settings, keys and chats. Notes go whole, whatever is in them, and the server takes out what looks like a key or a password. If a skill has other files, such as scripts, or there are other texts right beside an agent's own, only their names are sent, so that you know what's missing. In a `.zip` or `.tar.gz`, a folder that's only a link to somewhere else stays behind too, and is named.

You can also use a backup. Your browser opens a `.zip` itself and sends the same files as from a folder. A `.tar.gz` of up to 10 MB is sent whole, with the keys and chats in it. Nanocrew doesn't open those, and keeps nothing of them. If you'd rather not send them, or it's larger, unpack it and choose the folder.

## From ChatGPT, Claude or another assistant

Copy the prompt, send it to the assistant, and paste its whole reply. It writes down your instructions, what it remembers about you, and what it often does for you. An assistant can only tell what it can see, so check that nothing important is missing. If it had to stop in the middle, write "go on", and paste both replies one after the other.

## What becomes of it

| There                                 | Here                                                                                                   |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| Name, title, instructions             | A nano's name, role and instructions                                                                   |
| Memories, and what it knows about you | The nano's own memory, up to 16,000 characters                                                         |
| Skills                                | Skills of yours, which only that nano may use. One with a name you already have gets a number          |
| Routine on a schedule                 | A paused routine with the same schedule. Times go by the timezone of your account                      |
| Webhook, Linear, Sentry, PagerDuty    | A paused routine with a webhook. You make its key                                                      |
| GitHub                                | A paused routine for pushes, issues or pull requests. You make its key and add it to the repository    |
| Email, Slack, anything else           | A paused routine without anything that starts it                                                       |
| Groups                                | A group with the same members, if all of them come over. Members who aren't in the import are left out |
| Connected apps                        | A line in the list of what's left to do. Connect them in Settings                                      |
| Chats, files and sign-ins             | They stay where they are                                                                               |

After the import you get a list of what's left to do. It's only shown then, so copy it if you want to do some of it later.

## Good to know

- **It's someone else's text.** A bot may have picked up something harmful, and it could be in its instructions, memory, skills or routines. Memory, skills and routines stay marked as not checked until you say they look right, and until then your nanos ask before they do anything lasting because of them, other than saving to memory. A nano's instructions count as yours from the moment you import them. That's why a bot with long instructions can only be ticked once you've opened all of them.
- **Nothing starts by itself.** Every routine is paused, no app is connected, and no rule or setting changes. Turn a routine off in the other app before you turn it on here, or it runs twice.
- **Nothing goes missing without a word.** Under **Stays behind** you see what was too long, too much, or something Nanocrew doesn't know.
- **Keys and passwords are left out.** Nanocrew finds them by how they look. It says what each looked like and where it was, such as “a password in its memory”, and never shows it. It can't know every kind, so look for yourself as well.
- **If the connection breaks,** press Import again on the same page. If that doesn't work, because the file has changed since, start over and choose it again. Bots that didn't make it come over then. A nano that's there already stays as it is, also if you ticked something else since. If you choose the same file later, bots that are here already start out unticked.
- **If one bot fails,** the others still come over, and you see why.
