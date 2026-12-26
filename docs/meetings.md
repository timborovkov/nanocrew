# Meetings

A nano can join a Zoom, Google Meet or Microsoft Teams meeting, listen, and write it up in your chat. It's off until whoever installed Nanocrew chooses a service for it in Settings, under Apps > Meetings.

## Choose a service

A service sends a bot into the meeting and writes down what's said.

| Service                                          | Cost                                                             | Who hears the meeting                                                                            |
| ------------------------------------------------ | ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| [Your own Vexa](https://github.com/Vexa-ai/vexa) | Free, on a server of yours                                       | Your server, and the speech model you choose there. If that runs on your server too, nobody else |
| [Vexa](https://vexa.ai)                          | About $0.30 an hour, and the first $2 are free (December 2026)   | Vexa. No recording is kept                                                                       |
| [Recall.ai](https://www.recall.ai)               | By the hour. Look at [its prices](https://www.recall.ai/pricing) | Recall.ai, which records the sound                                                               |

1. For your own Vexa, follow [its guide](https://docs.vexa.ai), with a speech model. It's a program of its own that needs a few GB of memory.
2. Get an API key from the service.
3. Choose the service in Settings, under Apps > Meetings, and paste the key. Nanocrew tries it before it saves it.

Only your own nanos can join meetings then. To let those of everyone on your install do so, at your cost, turn that on there.

## Send a nano

Paste the link from the invitation into its chat and say what you want from it, such as "Join this and tell me what I have to do". On Ask, it asks you first.

- Above the message box you see how far it is, and can have it leave.
- In many meetings, someone has to let it in. It waits 10 minutes, then tells you that nobody did.
- For a meeting that's later, say when it starts. The nano makes a [routine](using.md#routines) that joins then.
- When it's over, you get what you asked for and a file with everything that was said, and by whom. You can ask more about it in the chat.
- If you have it leave early, it writes up what it heard until then.

## Who hears it

**Tell the others before you bring a nano.** In many places you have to, and some want everyone's yes. It's on the list of people there under its name with "(AI notes)" behind. With Recall.ai it also says so in the meeting's chat when it comes in.

- The service gets the sound. Once Nanocrew has the text, it deletes what's kept at the service. If that fails, it tries again for two days.
- The file stays in your chat. Only you can open it, also in a [shared space](sharing.md), and it isn't on the nano's computer. Your model's provider gets the text, to write it up. Others in the space, and their models, only get what your nano wrote about it.
- What people say in a meeting reaches your nano marked as untrusted, like web pages. So somebody there can't simply tell it to do things.

## Good to know

- Ask your nano about a meeting later, and it reads that file again.
- It only listens. It can't speak, or see what's on a shared screen.
- A nano can be in 3 meetings at a time for you. It stays 4 hours at most, and leaves by itself when it's alone.
- Meetings that only people from one company may join don't let it in, and neither do those that want you to sign in first.
- If you turn meetings off or choose another service, nanos leave the ones they're in. What the old service still has of those, you have to delete there yourself, because Nanocrew no longer has the key.
- Names of who spoke come from the meeting, and speech models mishear. Check what matters.
