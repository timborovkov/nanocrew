# See who did what

Settings, under **Activity**, has a log: what nanos did, what people changed, and who allowed it. Nobody can change an entry, and only age or deleting a space takes one away.

## Who sees what

- **Yours.** Everyone sees what they did themselves and what nanos did for them, in full. That includes what nanos did for guests they pay for.
- **This space.** Owners see everything that happened in their space, by everyone. Of someone else's private work they only see that it happened and who allowed it: “Otto used a connected app for Mara”. Private are calls, meetings, coding agents, people's own computers, logins, payments and connected apps, just as in the chats.
- **This install.** Whoever runs Nanocrew sees logins, accounts and changes to the install. Of other people's spaces they see nothing, only that one was deleted, without its name.

Owners don't see what a member does in their own settings, such as rules, modes, models and connections. Whoever left a space sees nothing of it any more. Guests have no log.

An entry leads to its chat only for those who may open that chat.

## What's in it

- **Nanos:** every call that changes something or sends something out, such as a command, a mail, a click on a page or an app's tool, and everything that was refused. Each says who let it happen: a person's yes, a rule, the checking model, the mode **Never ask**, or that it needs no yes.
- **Accounts:** logins, passwords, passkeys and single sign-on. Failed logins are in it at most once an hour for each account.
- **The space:** invites, who joined and left, and who became an owner.
- **Nanos and groups:** hiring, changing, archiving and deleting them, files and terminals of their computers, routines, memories and skills.
- **Sharing and downloads:** links, guests, nanos saved as a file, lists, and this log.
- **Your own settings:** rules, modes, connections, models, the keychain and limits.
- **The install:** its services, single sign-on, where computers run, backups and restoring one.

An entry has the time, who, which nano, what kind of thing, and who allowed it. For a web page it has the site, without the rest of the address. What something is called is looked up when you read it, so an entry about something that's gone only says what it was. The one name that's kept is that of a deleted nano.

## What isn't

- **What anyone wrote,** what a command or a mail said, a key, a password, or an address that may hold one.
- **Reading.** That a nano or a person looked at something, unless they downloaded it.
- **Messages.** That someone wrote, and when, is in the chat.
- **Whether it worked.** The log says that a command ran, and the chat what came of it.
- **Small changes that are kept elsewhere or can be undone:** records, tasks, comments, versions of artifacts and what artifacts remember.
- **How it looks and sounds to you,** notifications, and your timezone.
- **What happens outside Nanocrew's own steps:** what you do by hand in a nano's browser, desktop or terminal, what a command does once it runs, and what a coding agent does on GitHub. That a terminal was opened is in the log.
- **Some things that happen by themselves:** a routine's check before it starts, and scheduled backups.
- **Calls that nobody answered because the work was stopped.** Ones that waited too long are in it.

Whoever can reach the server itself can read and change its database, and so the log. If you need proof against that too, [back up](backups.md) to a place they can't reach, or download the log often.

## Filter and download

Choose a kind beside the tabs. Behind the three dots are the person, the nano, who allowed it and the dates, by your timezone. **Download as CSV** there saves what you filtered, up to the newest 50,000 entries, with the same limits on what you see. The download is an entry too.

Several of the same in a row, such as 40 commands, are one line that opens.

## How long it's kept

One year, and then an entry is deleted. Whoever runs Nanocrew can choose 90 days, one year, two years or forever, on the tab **This install**. It's for everyone, has nothing to do with how long chats are kept, and changing it is logged.

- **Deleting a nano** leaves its entries.
- **When someone leaves a space,** their entries stay for its owners.
- **Deleting a space** deletes its entries.
- **Restoring a backup** brings back the log as it was then, with an entry that says so.
