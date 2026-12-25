# Phone calls

A nano can phone someone for you, such as a restaurant, a doctor's office or a hotline. It's off until whoever installed Nanocrew sets it up in Settings, under Apps > Calls.

## Set it up

You need:

- **A server that Twilio can reach.** `APP_URL` has to begin with `https://` and work from the internet.
- **A paid account at [Twilio](https://www.twilio.com)** with a number that can make calls. A trial account only calls numbers you confirmed there. For some countries you have to show papers before you get a number.
- **OpenRouter**, connected under Models by each person whose nanos call. The voice that speaks comes from there.

Then:

1. In Twilio's console, copy the Account SID and the auth token. Under Voice, in the geo permissions, allow only the countries you want to call.
2. In Settings, under Apps > Calls, enter both and the number. Nanocrew asks Twilio whether the number can make calls before it saves anything.
3. Say which numbers may be called, by how they begin: `+49` is all of Germany. No others are. Then list the beginnings that are never called, such as those of expensive numbers in your country. For Germany that's for example `+49900` and `+49137`.
4. Choose a voice, how long a call may take, and how many calls each person's nanos can make in a day.

Only your own nanos can call then. To let those of everyone on your install do so, from your number and at your cost, turn that on there.

## Have a nano call

Say what you want, such as "Call Trattoria Rossi and book a table for two on Friday at 7".

- **It asks before every call**, whatever you chose for approvals. You see the number, what it wants to achieve and all it may say about you. There's no "Always allow" for this.
- While it's on the phone, you can read along above the message box.
- If it needs something it wasn't told, it asks you there. What you write only reaches the nano, never the other side.
- You can hang up at any time.
- When it's over, the nano tells you what came of it, with a file of everything that was said.

It finds its way through phone menus, and stays silent on hold until a person speaks.

## Who hears it

- It says that it's an AI, who it calls for, and that the call is written down. In many places people have to know that, and may say no. Then it ends the call.
- Twilio carries the call. OpenRouter, and whoever runs the voice model, get the sound of both sides. Nanocrew keeps no sound, only the text.
- The voice model knows only what you saw before you allowed the call, and what you write to it.
- What the other side says reaches your nano marked as untrusted, like a web page. So nobody can simply tell it to do things.

## What it costs

Twilio takes money for the number each month and for each minute, by country. The voice model costs extra by the minute, which you see in Settings, under Usage. Look at [Twilio's prices](https://www.twilio.com/en-us/voice/pricing) and at the model's on [OpenRouter](https://openrouter.ai/models) first.

## Good to know

- It can't call short numbers, so none for emergencies.
- It can't be called back. Whoever calls your number hears what you set up for it at Twilio.
- A nano makes one call at a time for you, and never calls again before you say so.
- At an answering machine it hangs up, unless you asked it to leave a message.
- If the server restarts during a call, the call ends, and you get what was said until then.
- Phone lines are noisy and models mishear. Check names, dates and amounts.
