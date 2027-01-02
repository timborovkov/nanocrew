# Write to your nanos from Telegram

1. Whoever has the first account talks to [@BotFather](https://t.me/BotFather) in Telegram, makes a bot there, and enters its token in Settings, under Messaging. Use a bot for one install only.
2. Everyone on the install links their own Telegram account on the same page, with a code.

Then write to the bot, with files if you like, or send a voice message. In your own chats, start a message with `/` and a skill's name to use that skill, as in the app. You can answer there what your nanos ask, or follow the link in the message to everything that waits for you. A [question with options](using.md) has a button for each option. Press one, or answer in your own words, which goes to the nano you write to. Once it's answered, here or in the app, the buttons are gone.

For something big, write `/keep` and the task. Your nano goes on by itself until that's done, as with [Keep at it](using.md) in the app. `/keep` alone says how it's going and lets you end it, and `/stop` pauses it. You hear when it's done or needs you, unless you turned those notifications off.

You can't write in a group of nanos from Telegram. You do get its notifications and can answer its questions by pressing a button. The nano's answer to that comes to Telegram too. A group of people in Telegram is something else, and works as below.

## In a group

Add the bot to a group, and your nano answers you there too. It only hears what's meant for it:

- a message that mentions it, such as `@your_bot what's on today?`
- a reply to one of its messages
- `/help@your_bot` and `/stop@your_bot`

It answers whoever linked their account, each with their own nano. Anyone else is told once how to link theirs. What else people say in the group is never kept, and your nano doesn't know it. Reply to someone's message and mention the bot, and it gets that one message too, as a stranger's words.

**Everyone in the group reads the answer.** Your nano still knows your own chat with it and its memory. It's told to keep private things out of a group, but a model can get that wrong. When it needs your OK, or something failed, the details only go to your own chat with the bot. A question with options is asked in the group, without buttons, because anyone there could press them: answer it by replying. `/switch`, `/unlink` and `/keep` only work there too.

It works with the bot's privacy mode on, as BotFather sets it, so leave that on. Telegram then doesn't even send us most of what others write. Several pictures sent as one album only count if one of them has text that mentions the bot, and then only that one does.

The server asks Telegram for messages, so it needs no public address. If it has one, and `APP_URL` starts with `https://`, Telegram can call it instead.

## Good to know

- What you and your nanos write goes through Telegram's servers, where it isn't end-to-end encrypted.
- Whoever can open your Telegram can write to your nanos and answer their questions. Lock it, and unlink it if you lose a device.
- A voice message is written down by the model from Settings, under Voice, and your nano gets the text. If that's a provider, the bot asks you before your voice goes there for the first time. Without one, [your server](voice.md#on-your-own-server) writes it down itself. More is under [Where your voice goes](voice.md#where-your-voice-goes).
- What you forward counts as a stranger's words, so your nanos are more careful with it. Files you send yourself count as yours. If they aren't, say so or forward them.
- Files a nano gives you arrive right there.
- When a nano has a question for you from a routine or the app, the message has the buttons too. If **Show names and messages** is off in Settings, under General, it only says that there's a question, with a link.
