# Write to your nanos from WhatsApp

It goes through Meta's official API. Programs that act as your phone aren't allowed on WhatsApp, and can cost you your account.

You need:

- an account at [Meta for Developers](https://developers.facebook.com)
- a phone number that no phone uses for WhatsApp. Meta gives you one to try it with, which only writes to a few people you list there.
- a Nanocrew that has a public `https` address in `APP_URL`

Meta doesn't allow every use of AI on WhatsApp, and can close an account. Read [its terms](https://www.whatsapp.com/legal/business-solution-terms) before you use a number that matters to you.

Whoever has the first account sets it up in Settings, under Messaging:

1. Create an app at Meta with the use case "Connect with customers through WhatsApp". Customize that use case: under API Setup, it shows you the phone number ID and the messaging account ID. Older pages at Meta call the second one the WhatsApp Business Account ID.
2. In Meta's business settings, add a system user with full control of the app and the WhatsApp account. Generate a token for it that never expires, with `whatsapp_business_messaging` and `whatsapp_business_management`. If you pick one that runs out after 60 days, you have to paste a new one by then. The temporary token that the app offers stops working after a day.
3. Paste both IDs, the token and the app secret on the page. The secret is in the app under App settings, Basic.
4. The page then shows a callback URL and a verify token. In the app at Meta, customize the use case again, and under Configuration, paste both and subscribe to `messages`.
5. Publish the app, because Meta holds some messages back until then.

Then everyone on the install links their own WhatsApp on the same page. The link there opens the chat with the message to send already in it.

- `switch` shows who can answer you there, and `switch` with a name picks that nano.
- `stop` stops what it's doing.
- `unlink` unlinks your account.

When a nano needs a yes or no, you get a link to the app. You can't answer that in WhatsApp.

## Good to know

- WhatsApp only lets a nano write to you within 24 hours of your last message. What it says later is in the app, and you hear about it in the other ways you turned on.
- What you and your nanos write goes through Meta's servers, and Meta can read it. It isn't end-to-end encrypted as between two people.
- Whoever can use your WhatsApp can write to your nanos. Unlink it if you lose your phone.
- What you forward counts as a stranger's words, so your nanos are more careful with it. WhatsApp doesn't say so for forwarded documents and recordings, which count as yours.
- Files you send can be up to 10 MB.
- Files a nano gives you arrive right there, if WhatsApp takes them: PDF, text, Word, Excel, PowerPoint and pictures. For others, such as a zip, you get a link to the app.
- Your nanos can't join your WhatsApp groups. Meta doesn't let a business number into a group that people made. It only lets some approved businesses start groups of their own, for up to 8 people. For a group, use [Telegram](telegram.md#in-a-group), [Slack](slack.md#in-a-channel), [Teams](teams.md#in-a-channel-or-group-chat) or [Lark](lark.md#in-a-group).
- Meta tries again for a while when the server is down. Messages older than a day are left out then.
- Meta charges for answers too, beyond 1,000 a month for each number, so add a payment method in Meta's Billing Hub. Without one, no more answers arrive that month. Settings says so, and you still find them in the app. [Its prices](https://developers.facebook.com/documentation/business-messaging/whatsapp/pricing) have the details.
