# Write to your nanos from Lark or Feishu

Feishu is what Lark is called in China. Each has servers and accounts of its own, so pick the one your company is on.

It needs an app in your own company. Whoever has the first account makes it in Settings, under Messaging:

1. Create a custom app in the console, and add the Bot feature to it.
2. Under Permissions, import the ones the page shows.
3. Copy the app's ID and secret from Credentials & Basic Info, and save them on the page.
4. Back in the console, under Events & Callbacks, choose to receive events through a persistent connection. It only lets you save that while your Nanocrew is connected, so this comes after step 3.
5. Add the event `im.message.receive_v1`.
6. Create a version for everyone who should use it, and publish it. Whoever manages your company there may have to allow it.

Use an app for one install only, or each gets some of the messages. The server opens the connection itself, so it needs no public address.

Then everyone on the install links their own account on the same page, with a code, and writes to the bot in its chat, with files if they like.

- `switch` shows who can answer you there, and `switch` with a name picks that nano.
- `stop` stops what it's doing.
- `unlink` unlinks your account.

When a nano needs a yes or no, you get a link to the app. You can't answer that in Lark.

## Good to know

- What you and your nanos write goes through Lark's or Feishu's servers. Whoever manages your company there may be able to read it.
- Whoever can use your account there can write to your nanos. Unlink it if you lose a device.
- **A message you forward counts as your own words.** Lark doesn't tell a bot which ones were forwarded. Copy a stranger's text into the app instead, or say whose it is.
- Only people in your company can use it, and only in the bot's own chat. Groups are left alone.
- What you write while the server is down arrives once it's back, up to a day later.
