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

When a nano needs a yes or no, you get a link to the app. You can't answer that in Slack.

## Good to know

- What you and your nanos write goes through Slack's servers. Whoever runs the workspace may be able to read direct messages there.
- Whoever can use your Slack account can write to your nanos. Unlink it if you lose a device.
- What you forward counts as a stranger's words, so your nanos are more careful with it. Files you send yourself count as yours.
- People from other workspaces can't use it, also not in a shared channel.
- What you write while the server is down arrives once it's back, up to a day later.
