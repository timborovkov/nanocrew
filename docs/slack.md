# Write to your nanos from Slack

It needs a Slack app in your own workspace. Whoever has the first account makes it in Settings, under Messaging:

1. Choose "Create the app in Slack". Everything the app needs is filled in, so pick your workspace and create it.
2. In the app's settings, under Basic Information, App-Level Tokens, generate a token with `connections:write`. It starts with `xapp-`.
3. Under Install App, install it to your workspace and copy the bot's token. It starts with `xoxb-`. In some workspaces an admin has to allow it first.
4. Paste both tokens on the page.

Use an app for one install only, or each gets some of the messages. The server opens the connection to Slack itself, so it needs no public address.

Then everyone on the install links their own Slack account on the same page, with a code, and writes to the app in a direct message, with files if they like.

- `switch` shows who can answer you there, and `switch` with a name picks that nano.
- `stop` stops what it's doing.
- `unlink` unlinks your account.
- To use a skill, type a space before the `/`. Slack keeps messages that start with a slash to itself.

## When a nano asks you something

A [question with options](using.md) has a button for each option. Press one, or answer in your own words, which goes to the nano you write to. Once it's answered, here or in the app, the buttons are gone and the message says what you picked.

Did you set up Slack before there were buttons? [Turn them on](updates.md#from-033-to-the-next-version) first. Until then the options come as a numbered list, and you answer with a number.

When a nano needs a yes or no to something it wants to do, you get a link to the app. You can't answer that in Slack, and no button there does.

## In a channel

Invite the app to a channel, and mention it in a message there. Your nano answers in a thread. Mention it each time, also in that thread. It only gets the messages that mention it, so it doesn't know what else was said.

It answers whoever linked their account, each with their own nano, and tells anyone else once how to do that. `help` and `stop` work there. The rest only does in your own chat with the app.

**Everyone in the channel reads the answer.** Your nano still knows your own chat with it and its memory. It's told to keep private things out of a channel, but a model can get that wrong. When it needs your OK, or something failed, the details only go to your own chat with the app. A question with options is asked in the channel, without buttons, because anyone there could press them: answer it by mentioning the app.

Did you set up Slack before channels worked? [Update the app](updates.md#from-031-to-032) first.

## Good to know

- What you and your nanos write goes through Slack's servers. Whoever runs the workspace may be able to read direct messages there.
- Whoever can use your Slack account can write to your nanos. Unlink it if you lose a device.
- What you forward counts as a stranger's words, so your nanos are more careful with it. Files you send yourself count as yours.
- Files a nano gives you arrive right there, in a channel in the same thread. Did you set up Slack before that worked? [Update the app](updates.md#from-031-to-032) first. Until then you get a link.
- People from other workspaces can't use it, also not in a shared channel.
- What you write to the app alone while the server is down arrives once it's back, up to a day later. A mention in a channel and a press on a button don't, so do that again.
- When a nano has a question for you from a routine or the app, the message has the buttons too. If **Show names and messages** is off in Settings, under General, it only says that there's a question, with a link.
