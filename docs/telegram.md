# Write to your nanos from Telegram

1. Whoever has the first account talks to [@BotFather](https://t.me/BotFather) in Telegram, makes a bot there, and enters its token in Settings, under Messaging. Use a bot for one install only.
2. Everyone on the install links their own Telegram account on the same page, with a code.

Then write to the bot, with files if you like, or send a voice message. In your own chats, start a message with `/` and a skill's name to use that skill, as in the app. You can answer there what your nanos ask, or follow the link in the message to everything that waits for you. A [question with options](using.md) comes as a numbered list: answer with a number, or in your own words.

For something big, write `/keep` and the task. Your nano goes on by itself until that's done, as with [Keep at it](using.md) in the app. `/keep` alone says how it's going and lets you end it, and `/stop` pauses it. You hear when it's done or needs you, unless you turned those notifications off.

You can't write in a group of nanos from Telegram. You do get its notifications and can answer its questions.

The server asks Telegram for messages, so it needs no public address. If it has one, and `APP_URL` starts with `https://`, Telegram can call it instead.

## Good to know

- What you and your nanos write goes through Telegram's servers, where it isn't end-to-end encrypted.
- Whoever can open your Telegram can write to your nanos and answer their questions. Lock it, and unlink it if you lose a device.
- A voice message is written down by the model from Settings, under Voice, and your nano gets the text. The bot asks you before your voice goes there for the first time. More is under [Where your voice goes](voice.md#where-your-voice-goes).
- What you forward counts as a stranger's words, so your nanos are more careful with it. Files you send yourself count as yours. If they aren't, say so or forward them.
