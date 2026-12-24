# Speak to your nanos

Press the microphone in the message box, say what you want, and press the check mark. The text lands where your cursor was, so you can read it before you send it. The cross or Escape gives up. A recording can be up to ten minutes long.

If the connection drops, the recording waits in the message box until you try again or dismiss it. If you go to another chat while you speak, the text goes to the chat you spoke in.

Settings, under Voice, has **Send right away** if you don't want to check the text first.

## What you need

- **HTTPS, or Nanocrew on the same computer.** Browsers don't allow the microphone anywhere else. [Run it on a server](server.md) shows how to get HTTPS. Without it, the microphone on your phone's keyboard still works.
- **Something that listens.** With OpenRouter, OpenAI, xAI or Gemini under Models, it works at once. You can pick another model in Settings, under Voice. A Claude key or a ChatGPT plan can't listen.

| Connection | Listens unless you pick another | About                      |
| ---------- | ------------------------------- | -------------------------- |
| OpenAI     | GPT Transcribe                  | half a cent a minute       |
| OpenRouter | GPT Transcribe                  | half a cent a minute       |
| xAI        | Grok Voice Transcribe 2.0       | a sixth of a cent a minute |
| Gemini     | Gemini Transcribe 1             | a third of a cent a minute |

If you have several and picked none, the first in this list listens. These prices are from December 2026. [Usage](costs.md) shows what yours cost.

Your own server works too, if it has OpenAI's `/audio/transcriptions`. Pick it in Settings and type the model's name.

Without any of these, Nanocrew uses your browser's own speech recognition, if it has one. On an iPhone or iPad that often stops by itself, so use the keyboard's microphone there.

## Where your voice goes

Nanocrew tells you before your voice goes somewhere for the first time, and again when that changes. It sends the sound to the provider, gets the text back, and keeps no copy of the sound.

- **OpenRouter** passes it on to a company that runs the model. Nanocrew only allows ones that don't train on it, and doesn't offer free models, because those may.
- **Gemini**'s free plan lets Google use it to improve its products.
- **Your browser** may send it to its maker. Chrome sends it to Google.

If the model you picked is gone, nothing listens until you pick another one. Nanocrew never sends your voice to someone else instead.

Shared pages, and whatever is embedded in a page, can't use the microphone.
