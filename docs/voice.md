# Speak to your nanos

Press the microphone in the message box, say what you want, and press the check mark. The text lands where your cursor was, so you can read it before you send it. The cross or Escape gives up. A recording stops by itself after ten minutes.

If the connection drops, the recording waits in the message box until you try again or dismiss it. If you go to another chat while you speak, the text goes to the chat you spoke in. While a recording is being written down or waits for you, you can't start another one. If its chat isn't open, a line at the top of the page takes you there.

Settings, under Voice, has **Send right away** if you don't want to check the text first. If you go on typing before your words are there, they wait for you to send them.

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

Nanocrew tells you before your voice goes somewhere for the first time, and again when that changes. It only remembers the last place you agreed to. If that changes while you speak, the recording waits until you agree to the new place. Another key for the same provider also counts as another place, because someone else may pay for it.

Your server sends the sound to the provider and gets the text back. While the sound comes in, it's in a temporary file on your server, which is deleted before the sound goes on. No copy is kept.

- **OpenRouter** passes it on to a company that runs the model. Nanocrew only allows ones that don't train on it, and doesn't offer free models, because those may.
- **Gemini**'s free plan lets Google use it to improve its products.
- **A server's key for another address.** If whoever runs Nanocrew set one up with an address of their own, you see that address instead of the provider's name.
- **Your browser** may send it to its maker. Chrome sends it to Google.

If the model you picked is gone, nothing listens until you pick another one. Nanocrew never sends your voice to someone else instead.

Shared pages, and whatever is embedded in a page, can't use the microphone.
