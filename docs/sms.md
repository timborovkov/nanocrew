# Text your nanos

For when you have no internet. It goes through a phone company, which charges for the number and for each message. You can pick Twilio, Telnyx or 46elks. What that costs differs a lot between countries, so look at the prices of [Twilio](https://www.twilio.com/en-us/sms/pricing), [Telnyx](https://telnyx.com/pricing/messaging) or [46elks](https://46elks.com/pricing) first.

Whoever has the first account sets it up in Settings, under Messaging:

1. Make an account there and get a number that can send text messages in your country. In some countries you have to register the number or yourself first.
2. Pick the company on the page, and paste what it asks for.

For each company there's something to know:

- **Twilio**: a trial account isn't enough, because it doesn't let anyone send texts of their own. Under Messaging, Geo permissions, allow the countries you text from. In the number's settings, clear what it does when a message comes in. New numbers answer with a sample text, which costs too.
- **Telnyx**: it only passes messages on to servers it can reach, so `APP_URL` has to begin with `https://` and work from the internet. If the number has no messaging profile yet, Nanocrew makes one. If its profile already sends messages somewhere else, Nanocrew leaves that alone and says so.
- **46elks**: nothing else.

The server asks Twilio and 46elks for new messages every few seconds, so with them it needs no public address. It only does that once someone links their number.

Then everyone on the install links their own number on the same page, with a code.

- `switch` shows who can answer you, and `switch` with a name picks that nano.
- `halt` stops what it's doing.
- `commands` shows these words again.

You get the start of an answer, and a link to the rest. When a nano needs a yes or no, you get a link to the app too.

## Good to know

- **Anyone who knows your number could make a text look like it's from you.** So a nano never works unchecked on what came by SMS, even if you set it to never ask. Such a text also can't approve anything or unlink your number.
- `STOP` belongs to the carriers. It also stops the work, but after that Twilio and Telnyx send you nothing until you text `START`.
- Your carrier and the phone company can read what you and your nanos write. Twilio keeps it in the United States. 46elks is in Sweden.
- Pictures and other files don't get through. For files a nano gives you, you get a link to the app.
- A stranger gets no answer, so nobody can run up your bill.
- Notifications are off here until you turn them on.
- Unlink your number when you give it up, because someone else gets it later.
- What you write while the server is down arrives once it's back, up to a day later. Through Telnyx it's lost.
