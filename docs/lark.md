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

## In a group

Add the bot to a group, and mention it in a message there. Your nano answers in the group. It only gets the messages that mention it, so it doesn't know what else was said.

It answers whoever linked their account, each with their own nano, and tells anyone else once how to do that. `help` and `stop` work there. The rest only does in the bot's own chat.

**Everyone in the group reads the answer.** Your nano still knows your own chat with it and its memory. It's told to keep private things out of a group, but a model can get that wrong. What it asks you and why something failed only goes to your own chat with the bot.

Did you set up Lark before groups worked? [Add the new permission](updates.md#from-031-to-032) first.

## Good to know

- What you and your nanos write goes through Lark's or Feishu's servers. Whoever manages your company there may be able to read it.
- Whoever can use your account there can write to your nanos. Unlink it if you lose a device.
- **A message you forward counts as your own words.** Lark doesn't tell a bot which ones were forwarded. Copy a stranger's text into the app instead, or say whose it is.
- Files a nano gives you arrive right there. Did you set up Lark before that worked? [Add the new permission](updates.md#from-031-to-032) first. Until then you get a link.
- Only people in your company can use it.
- What you write to the bot alone while the server is down arrives once it's back, up to a day later. If a mention in a group gets no answer, send it again.
