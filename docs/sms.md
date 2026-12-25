# Text your nanos

For when you have no internet. It goes through [Twilio](https://www.twilio.com), which charges for the number and for each message. What that costs differs a lot between countries, so look at [its prices](https://www.twilio.com/en-us/sms/pricing) first.

Whoever has the first account sets it up in Settings, under Messaging:

1. Make an account at Twilio and get a number that can send text messages in your country. In some countries you have to register the number or yourself first. A trial account isn't enough, because it doesn't let anyone send texts of their own.
2. At Twilio, under Messaging, Geo permissions, allow the countries you text from.
3. Paste the Account SID, the auth token and the number on the page.
4. In the number's settings at Twilio, clear what it does when a message comes in. New numbers answer with a sample text, which costs too.

The server asks Twilio for new messages every few seconds, so it needs no public address. It only does that once someone links their number.

Then everyone on the install links their own number on the same page, with a code.

- `switch` shows who can answer you, and `switch` with a name picks that nano.
- `halt` stops what it's doing.
- `commands` shows these words again.

You get the start of an answer, and a link to the rest. When a nano needs a yes or no, you get a link to the app too.

## Good to know

- **Anyone who knows your number could make a text look like it's from you.** So a nano never works unchecked on what came by SMS, even if you set it to never ask. Such a text also can't approve anything or unlink your number.
- `STOP` belongs to the carriers. It also stops the work, but after that Twilio sends you nothing until you text `START`.
- Your carrier and Twilio can read what you and your nanos write. Twilio keeps it in the United States.
- Pictures and other files don't get through.
- A stranger gets no answer, so nobody can run up your bill.
- Notifications are off here until you turn them on.
- Unlink your number when you give it up, because someone else gets it later.
- What you write while the server is down arrives once it's back, up to a day later.
