# Phone calls

A nano can phone someone for you, such as a restaurant, a doctor's office or a hotline. You can also call your nano and talk with it. Both are off until whoever installed Nanocrew sets them up in Settings, under Calls.

## Set it up

You need:

- **A server that can be reached.** `APP_URL` has to begin with `https://` and work from the internet.
- **A paid account at a phone company**, with a number that can make calls. You can pick [Twilio, Telnyx or 46elks](#which-phone-company). For some countries you have to show papers before you get a number.
- **OpenRouter**, connected under Models by each person whose nanos call. The voice that speaks comes from there.

Then:

1. Get the account ready, as described below for each company.
2. In Settings, under Calls, pick the company and enter what it asks for. Nanocrew checks there whether the number can make calls before it saves anything.
3. Say which numbers may be called, by how they begin: `+49` is all of Germany. No others are. Then list the beginnings that are never called, such as those of expensive numbers in your country. For Germany that's for example `+49900` and `+49137`.
4. Choose a voice, how long a call may take, and how many calls each person's nanos can make in a day.

Only your own nanos can call then. To let those of everyone on your install do so, from your number and at your cost, turn that on there.

To have people call their nanos on the same number, turn that on too. Nanocrew then tells the phone company to send the number's calls to your server. That replaces what you set up for its calls there, and the number stops taking calls when you turn this off again.

### Which phone company

All three can call people and take calls, and send [text messages](sms.md) too. You can use another one for text messages than for calls.

|                                        | Twilio                     | Telnyx                 | 46elks                    |
| -------------------------------------- | -------------------------- | ---------------------- | ------------------------- |
| What you enter                         | Account SID and auth token | API key and public key | API username and password |
| Says why nobody was reached            | Yes                        | Yes                    | Only if the line was busy |
| Stops ringing when you hang up         | Yes                        | Yes                    | No                        |
| Text messages without a public address | Yes                        | No                     | Yes                       |

- **[Twilio](https://www.twilio.com)**: copy the Account SID and the auth token from the console. Under Voice, in the geo permissions, allow only the countries you want to call. A trial account only calls numbers you confirmed there.
- **[Telnyx](https://telnyx.com)**: make an API key, and copy the public key that's beside the API keys. Then make an outbound voice profile that allows only the countries you want to call. Nanocrew uses the first one that's turned on, and adds a voice application of its own, which you can recognise by your server's name. If you want another profile, pick it in that application.
- **[46elks](https://46elks.com)**, from Sweden: copy the API username and password from the dashboard. Nanocrew adds a second number to the account, which only opens the line for the sound. If you hang up while it still rings, the phone goes on ringing for up to 45 seconds, but whoever picks up isn't connected. Callers hear recordings of an English voice instead of one that reads out loud, so they're told less when something is wrong.

What Nanocrew added at Telnyx or 46elks stays there when you turn calls off. You can delete it there.

## Have a nano call

Say what you want, such as "Call Trattoria Rossi and book a table for two on Friday at 7".

- **It asks before every call**, whatever you chose for approvals. You see the number, what it wants to achieve and all it may say about you. There's no "Always allow" for this.
- While it's on the phone, you can read along above the message box.
- If it needs something it wasn't told, it asks you there. What you write only reaches the nano, never the other side.
- You can hang up at any time.
- When it's over, the nano tells you what came of it, with a file of everything that was said.

It finds its way through phone menus, and stays silent on hold until a person speaks.

## Call your nano

This works once whoever installed Nanocrew turned it on.

1. In Settings, under Calls, enter your phone's number, pick the nano that answers, and get a code. You see the code only once, so save it with the number in your contacts.
2. Call the number, type in the code and talk.

- It's like [talking in real time](voice.md#talk-in-real-time) in the app, with the model you picked there, or else the one for calls. The nano gets what you ask for in your own words, and what comes of it is spoken. That's in the chat too. Small talk isn't.
- Anything that needs your yes waits for you in the chat. You can't allow it on the phone.
- **What it does because of a call is always checked**, even if you set it to never ask. Phone lines aren't safe: others may listen in, and a call can look like it comes from any number. That's also why there's a code. After 20 wrong ones in a row you need a new code.
- A call takes as long as the setting allows, and 55 minutes at most. It ends after three minutes in which nobody says anything, or fifteen while the nano works.
- Your phone has to show its number. If two of you share a phone, the code tells you apart.

Anyone else who calls hears that the number belongs to an assistant and can't take calls.

## Who hears it

- When it calls someone, it says that it's an AI, who it calls for, and that the call is written down. In many places people have to know that, and may say no. Then it ends the call.
- The phone company you picked carries the call. OpenRouter, and whoever runs the voice model, get the sound of both sides. Nanocrew keeps no sound, only the text.
- When it calls someone, the voice model knows only what you saw before you allowed the call, and what you write to it. When you call, it knows the nano's name and job, your name, the last messages of your chat, and what comes of your requests.
- Only you can open the file of what was said, also in a [shared space](sharing.md), and it isn't on the nano's computer. Others there, and their models, only get what your nano wrote about it. Ask your nano about a call later, and it reads that file again.
- What the other side says reaches your nano marked as untrusted, like a web page. So nobody can simply tell it to do things.

## What it costs

The phone company takes money for the number each month and for each minute, by country. The voice model costs extra by the minute, which you see in Settings, under Usage. Look at the prices of [Twilio](https://www.twilio.com/en-us/voice/pricing), [Telnyx](https://telnyx.com/pricing) or [46elks](https://46elks.com/pricing) and at the model's on [OpenRouter](https://openrouter.ai/models) first.

## Good to know

- It can't call short numbers, so none for emergencies.
- It can't be called back by whoever it called.
- A nano makes one call at a time for you, and never calls again before you say so.
- At an answering machine it hangs up, unless you asked it to leave a message.
- If the server restarts during a call, the call ends, and you get what was said until then.
- Phone lines are noisy and models mishear. Check names, dates and amounts.
