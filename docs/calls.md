# Phone calls

A nano can phone someone for you, such as a restaurant, a doctor's office or a hotline. You can also call your nano and talk with it. Both are off until whoever installed Nanocrew sets them up in Settings, under Apps > Calls.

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

To have people call their nanos on the same number, turn that on too. Nanocrew then tells Twilio to send the number's calls to your server. That replaces what you set up for its calls at Twilio, and the number stops taking calls when you turn this off again.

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

1. In Settings, under Apps > Calls, enter your phone's number, pick the nano that answers, and get a code. You see the code only once, so save it with the number in your contacts.
2. Call the number, type in the code and talk.

- It's like [talking in real time](voice.md#talk-in-real-time) in the app, with the model you picked there, or else the one for calls. The nano gets what you ask for in your own words, and what comes of it is spoken. That's in the chat too. Small talk isn't.
- Anything that needs your yes waits for you in the chat. You can't allow it on the phone.
- **What it does because of a call is always checked**, even if you set it to never ask. Phone lines aren't safe: others may listen in, and a call can look like it comes from any number. That's also why there's a code. After 20 wrong ones in a row you need a new code.
- A call takes as long as the setting allows, and 55 minutes at most. It ends after three minutes in which nobody says anything, or fifteen while the nano works.
- Your phone has to show its number. If two of you share a phone, the code tells you apart.

Anyone else who calls hears that the number belongs to an assistant and can't take calls.

## Who hears it

- When it calls someone, it says that it's an AI, who it calls for, and that the call is written down. In many places people have to know that, and may say no. Then it ends the call.
- Twilio carries the call. OpenRouter, and whoever runs the voice model, get the sound of both sides. Nanocrew keeps no sound, only the text.
- When it calls someone, the voice model knows only what you saw before you allowed the call, and what you write to it. When you call, it knows the nano's name and job, your name, the last messages of your chat, and what comes of your requests.
- Only you can open the file of what was said, also in a [shared space](sharing.md), and it isn't on the nano's computer. Others there, and their models, only get what your nano wrote about it. Ask your nano about a call later, and it reads that file again.
- What the other side says reaches your nano marked as untrusted, like a web page. So nobody can simply tell it to do things.

## What it costs

Twilio takes money for the number each month and for each minute, by country. The voice model costs extra by the minute, which you see in Settings, under Usage. Look at [Twilio's prices](https://www.twilio.com/en-us/voice/pricing) and at the model's on [OpenRouter](https://openrouter.ai/models) first.

## Good to know

- It can't call short numbers, so none for emergencies.
- It can't be called back by whoever it called.
- A nano makes one call at a time for you, and never calls again before you say so.
- At an answering machine it hangs up, unless you asked it to leave a message.
- If the server restarts during a call, the call ends, and you get what was said until then.
- Phone lines are noisy and models mishear. Check names, dates and amounts.
