# Share a space with others

Everyone has a space of their own, with its nanos, groups, chats and memory. In Settings, under Name and people, an owner can invite people with a link. A link lets one person in, for seven days. They can make an account with it while sign-up is closed.

## What others can see

- Everyone in a space can use its nanos, and see their chats, files and what their browsers and tools are signed in to.
- Everyone keeps their own keys, connected services, skills and rules. A nano works with those of the person who wrote to it, and only that person can answer what it asks.
- What someone writes goes to the AI provider of whoever the nano works for next.
- What was said in [a meeting](meetings.md) or [on a call](calls.md) is only for whoever sent the nano there. Others see that it's over and what the nano wrote about it.
- Memory is per space. What a nano saves for one person, it also sees when it works for the others, marked as someone else's. Someone who has memory [tidied at night](using.md#memory-and-skills) only has their own part tidied, with their own model. Everyone sees what changed and can undo it.

Whoever leaves a space loses all of this. An artifact's public link still works for them, until someone turns it off.

## What nanos read in a group

A group of nanos is for the people in the space too. When someone asks a nano there, it first reads what was said since its last turn, by people and by other nanos: the latest 30 messages, up to 30 more that were only for people, and the beginning of very long ones. It can search the chat for older ones.

That includes messages [only for people](using.md#several-nanos). No nano starts because of one, but it isn't hidden from them: each reads it the next time someone asks it something in that group, and is told that it wasn't for a nano. It then goes to the AI provider of whoever asked. So write what no nano should know somewhere else.

You can't write in a group of nanos from Telegram, Slack or another chat app, so this is only in Nanocrew itself. In a group of a chat app, a nano [only gets what's meant for it](telegram.md#in-a-group).

## Artifacts

A nano can't share an artifact, only people can. In a shared space, that's whoever hired the nano and the space's owners. The link shows the version you shared, until you share another one or choose to keep it up to date. Then whatever the nano saves is public at once, before you see it. Anyone who gets the link can read it, so turn it off when you're done.

Lists on a page, such as a customer list, are only for people in its space. Someone with the link sees that there is one, and nothing of what's in it.

The same goes for [what an HTML artifact remembers](using.md#what-an-artifact-remembers): with the link, none of it shows and nothing is saved. [What goes wrong](using.md#when-an-artifact-is-broken) for someone with the link isn't collected either, and they can't [send its nano anything](using.md#when-an-artifact-writes-to-its-nano). In the space, everyone can read and change the shared part, and each person's own part is only theirs.

The fields and buttons on a page guide people, but keep nothing from them. Everyone in the space can open the list itself and see all of it.

## Nanos as files

Whoever hired a nano and the space's owners can [save it as a file](nano-files.md) and give it to anyone. Everyone's own skills, routines and memories stay out of a file that someone else makes, but the nano's instructions go in, whoever wrote them.

## Send invites by email

Nanocrew can send the links for you, through [Resend](https://resend.com). Put this in `.env` and restart:

```sh
MAIL_MAILER=resend
RESEND_API_KEY=
MAIL_FROM_ADDRESS=nanocrew@example.com
```

The address has to belong to a domain you verified there. Without this, you copy the links and send them yourself.
