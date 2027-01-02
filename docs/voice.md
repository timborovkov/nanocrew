# Speak to your nanos, and listen to them

You can dictate a message, have a nano's answers read aloud, or just talk with a nano. Settings, under Voice, says which model does each, and lets you pick another. You don't have to pick anything first.

## Dictate a message

Press the microphone in the message box, say what you want, and press the check mark. The text lands where your cursor was, so you can read it before you send it. The cross or Escape gives up. A recording stops by itself after ten minutes.

If the connection drops, the recording waits in the message box until you try again or dismiss it. If you go to another chat while you speak, the text goes to the chat you spoke in. While a recording is being written down or waits for you, you can't start another one. If its chat isn't open, a line at the top of the page takes you there.

Settings, under Voice, has **Send right away** if you don't want to check the text first. If you go on typing before your words are there, they wait for you to send them.

### What you need

- **HTTPS, or Nanocrew on the same computer.** Browsers don't allow the microphone anywhere else. [Run it on a server](server.md) shows how to get HTTPS. Without it, the microphone on your phone's keyboard still works.
- **Something that listens.** With OpenRouter, OpenAI, xAI or Gemini under Models, it works at once. Without any of them, [your server listens itself](#on-your-own-server), free. You can pick something else in Settings, under Voice. A Claude key or a ChatGPT plan can't listen.

| Connection | Listens unless you pick another | About                      |
| ---------- | ------------------------------- | -------------------------- |
| OpenAI     | GPT Transcribe                  | half a cent a minute       |
| OpenRouter | GPT Transcribe                  | half a cent a minute       |
| xAI        | Grok Voice Transcribe 2.0       | a sixth of a cent a minute |
| Gemini     | Gemini Transcribe 1             | a third of a cent a minute |

If you have several and picked none, the first in this list listens. These prices are from December 2026. [Usage](costs.md) shows what yours cost.

Your own server works too, if it has OpenAI's `/audio/transcriptions`. Pick it in Settings and type the model's name.

You can also pick your browser's own speech recognition, if it has one. On an iPhone or iPad that often stops by itself. If Nanocrew [runs from source](development.md#write-down-speech) without the speech models, this is what people without a provider get.

### On your own server

Nanocrew can write down speech itself, with [TinyASR](https://github.com/dkaraush/tinyasr). It does so for everyone who has no provider that can listen. If you have one, that stays as it is, and you can pick **This server** in Settings, under Voice. It works for dictation, voice chats and voice messages from Telegram.

The sound doesn't leave your server, and nobody is paid for it. It gets more words wrong than a provider's model. In our test with recordings of English sentences, it got about one in ten wrong, and GPT Transcribe one in fifteen. With noise or other languages, the difference was larger.

English works from the start, and so do Russian and Ukrainian, which share its file. Whoever runs the install adds other languages in Settings, under Voice, and everyone there can use them:

- Each file is 30 to 40 MB, and is downloaded from Hugging Face once. Many languages share one, so they're added and removed together.
- Nobody has to say which language they speak. Nanocrew hears which of the added ones it is. If it can't tell, it takes it for English.
- If you speak one that isn't added, it says which one it seems to be. Whoever runs the install can add it right there, and what you said waits until then. Very short recordings are hard to tell apart, so one or two words in a language that isn't added may come back as English that makes no sense.
- If a download breaks off, nothing of it stays. Press **Try again**, or Nanocrew does it by itself within about an hour.
- The languages aren't in [backups](backups.md). After you restore one, Nanocrew downloads them again.

A minute of speech takes a few seconds, and the ten minutes that a recording can have took 20 to 45 seconds on a server with four cores. While several people speak at once, they wait for each other. It needs 200 to 350 MB of memory while it listens.

### Where your voice goes

Nanocrew tells you before your voice goes somewhere for the first time, and again when that changes. It only remembers the last place you agreed to. If that changes while you speak, the recording waits until you agree to the new place. Another key for the same provider also counts as another place, because someone else may pay for it.

Your server sends the sound to the provider and gets the text back. While the sound comes in, it's in a temporary file on your server, which is deleted before the sound goes on. No copy is kept.

- **OpenRouter** passes it on to a company that runs the model. Nanocrew only allows ones that don't train on it, and doesn't offer free models, because those may.
- **Gemini**'s free plan lets Google use it to improve its products.
- **A server's key for another address.** If whoever runs Nanocrew set one up with an address of their own, you see that address instead of the provider's name.
- **Your browser** may send it to its maker. Chrome sends it to Google.
- **This server** sends it to nobody. That's why Nanocrew doesn't ask before it listens itself.

If the model you picked is gone, nothing listens until you pick another one. Nanocrew never sends your voice to someone else instead.

Voice messages you send from [Telegram](telegram.md) go to the same place. There, the bot asks you first if that's a provider. Your browser's own speech recognition can't write those down, so they need a model or your server.

Shared pages, and whatever is embedded in a page, can't use the microphone.

## Talk with a nano

While the message box is empty, the button at its right starts a voice chat. Say something, and pause: your words are sent as soon as you've been quiet for about a second. The nano's answer is read aloud, and then it's your turn again. Everything is in the chat as text too.

- It uses the two models from Settings, under Voice: the one that writes down what you say, and the one that reads. Before the first time it says where both go. Without such models, your server listens and your device reads, where it can.
- The nano knows that you're talking, so it keeps its answers short, and puts anything long in a file.
- While it works you can go on talking. What you say joins the work, like a message you type. You also hear what it says on the way.
- **Interrupt** stops an answer. The microphone waits while an answer is read, so the nano doesn't hear itself, and you can't stop it by speaking.
- **Mute** closes your microphone for a while, **End** ends the voice chat. It also ends when you go to another chat, or when nobody says anything for three minutes, or fifteen while the nano works.
- What needs your yes still needs a press on its button in the chat.

An answer takes a few seconds, because it's written before it's read. What you pay is the same as for dictating and for reading aloud, and [Usage](costs.md) counts it there. Only sound that seems to be speech leaves your browser, so a silent room costs nothing. In a loud room it may take noise for speech, so mute it there while you don't talk.

### Talk in real time

With OpenRouter, you can pick a **real-time model** in Settings, under Voice. It hears you and speaks by itself, so it answers at once, and you can interrupt it by speaking. It's off until you pick one, because it costs more.

- It answers small talk by itself. For everything else it asks your nano, which gets what you said in your own words and works on it with its own model, tools and approvals. What comes of it is told to you, and all of it is in the chat.
- Small talk isn't kept. You see the last thing that was said above the bar, and the nano gets the talk so far when it's asked for something.
- What needs your yes still needs a press on its button in the chat. Saying yes isn't enough.
- **Mute** sends silence. The talk ends when nobody says anything for three minutes, or fifteen while the nano works, and after 55 minutes at most. You can have one at a time.

Your microphone's sound goes to your server the whole time, and from there to OpenRouter and the company that runs the model. They also get the nano's name and job, your name, the last messages of the chat, and what comes of your requests. Nanocrew says so before the first time, and doesn't keep the sound. Most of these models cost by the minute, also while you're silent. [Usage](costs.md) counts it under the nano, and a [limit](costs.md) you've reached ends the talk.

Voice chat is in a nano's own chat, not in groups. If your browser can't record, or doesn't say how loud it is, it tells you.

## Listen to an answer

Point at an answer, or click it, and press play beside it, in a nano's own chat or in a group. On a phone, hold your finger on the answer and choose **Read aloud**, and the buttons to pause and stop show while it plays. While it plays, the same button pauses it, and the square stops it. Only one thing is read at a time. It stops when you go to another chat or start to dictate.

A nano reads its words. In place of code it only says "Code", and it reads the name of a link instead of its address. It leaves out what's crossed out. After about twenty minutes it says that the rest is on your screen.

A nano's Profile has two more settings, which are only yours:

- **Voice** gives that nano a voice of its own.
- **Read answers aloud by itself** reads each new answer while that chat is open and in front of you. If several come in, it reads them one after the other. Pressing stop, dictating or leaving the chat ends that. Browsers only allow sound after you tapped or typed something on the page.

### What reads

| Connection | Reads unless you pick another | About                         |
| ---------- | ----------------------------- | ----------------------------- |
| OpenRouter | Gemini 3.8 Flash Lite TTS     | two cents a minute            |
| xAI        | Grok Voice TTS 1.0            | one and a half cents a minute |
| Gemini     | Gemini 3.8 Flash Lite TTS     | two cents a minute            |

If you have several and picked none, the first in this list reads. Google asks half its price until the end of 2026. [Usage](costs.md) shows what yours cost.

Your own server works too, if it has OpenAI's `/audio/speech`. Pick it in Settings, and type the names of the model and the voice. OpenAI's own speaking models end on 6 January 2027, so Nanocrew doesn't offer them. A Claude key or a ChatGPT plan can't speak.

Without any of these, your phone or computer reads with a voice of its own. That's free, and the text doesn't leave it. You can also pick that in Settings, or turn reading aloud off. Voices that would send the text to your browser's maker aren't offered.

### Where the text goes

Nanocrew tells you before the text of an answer goes to a model that reads it, and again when that changes. If the model you picked is gone, nothing reads until you pick another one.

Your server sends the text a few sentences at a time, and passes the sound on to you as it comes in. It's kept in memory while you listen, and for ten minutes after that at most. It's never saved. One part is read ahead, so if you stop early, you may pay for a sentence or two that you didn't hear. A part that breaks off is in Usage too, because its provider may charge for it.

What each provider may do with the text is the same as [with your voice](#where-your-voice-goes).
