# Let your nanos sign in and pay on websites

A nano can sign in with its browser by itself, with a login you save for it. It never sees the password.

Its computer needs [a web browser](computers.md#a-web-browser).

## What goes where

Never put a password or a key in a nano's memory: everything in there goes to your model's provider, and everyone in the space can read it. Don't send one in a chat either.

| What you have                  | Where it goes                                                                 |
| ------------------------------ | ----------------------------------------------------------------------------- |
| A login for a website          | Settings, under Keychain, or the card a nano shows when it needs one          |
| A payment card                 | Settings, under Keychain                                                      |
| An API key or token for an app | Settings, under Apps. [How that works](connections.md#with-an-api-key)        |
| A way in to a server over SSH  | The nano makes [a key of its own](computers.md#your-own-machines-and-servers) |

There's no place for other secrets, such as the code of a door.

## Just ask it

Tell a nano to do something on a site. When it needs a login it doesn't have, a card with a form shows in the chat. Enter your username and password there, and the nano signs in and goes on.

- What you enter goes to your keychain, for that nano alone, and never into the chat. Check the site on the card first: it's the only place the login is ever typed.
- Do you have a login for that site already, which this nano may not use yet? The card offers that one too.
- The nano signs in without asking once more this time. After that, it's up to **Ask me each time** on the card.
- **Sign in myself** opens its browser instead, and saves nothing.
- If a password changed, the nano can ask for a new one. With the same username, it replaces the old one.
- From Telegram and other chat apps, a link takes you to the card. Never send a password there.

A site that also wants codes from an authenticator app needs a key for them. Add that in Settings, as below.

## Save a login beforehand

In Settings, under Keychain. That's good for a routine, which may need the login while you're away.

- **Site** is the page you type the password on. Some services have an address of their own for that, such as `accounts.example.com`. The login works there and nowhere else, not even on a site under it.
- **Key for codes** is for sites with a second step. It's the key a site shows when you set up an authenticator app, as text or as an `otpauth://` address, and not one of the codes. With it, a nano can enter the codes too. Then both steps are in one place, so leave it out for accounts where that matters to you.
- **Who may use it** is all your nanos, unless you pick some.
- **Ask me each time** is on. You then say yes before each sign-in, on Never ask too. A routine waits up to 30 minutes for your answer, so turn it off for a login that routines need, or press **Always allow** on the card.

Then ask your nano to do something on that site.

## When you still have to step in

A nano asks you to use its browser for a CAPTCHA, a code from your phone or an email, a passkey, and for pages where signing in works in an unusual way. Nanos never solve or get around CAPTCHAs.

Many sites, X among them, look closely at logins from a new device or a server. They may ask for more, refuse the login or lock the account, and some don't allow automated use at all. Read their rules first, and use an account made for the nano where you can. The browser stays signed in, so this mostly comes up the first time.

## What a nano gets to know

- It sees the site, the username, and whether a login gives codes. Nanocrew types the password itself, right after checking that the page is on the login's site and sends the form there.
- A password only goes in a field that hides it. What's left in the field afterwards is deleted, and if the page repeats the password, the nano reads `[hidden]` instead.
- **Known limit:** the site itself gets the password, as it does from you. If it shows it in some other form, for example as a picture or with other characters between, the nano could read it.
- With [an older image](computers.md#if-you-have-an-older-image), commands could read what's typed in the browser, so nothing is typed there.

## Let a nano pay

Save a payment card in Settings, under Keychain. Then ask a nano to buy something. At the checkout, it asks you before it pays.

- **You say yes to every payment**, in every mode and also when a routine or another nano wants it. There's no "Always allow". You answer in Nanocrew, never in a chat app.
- The card in the chat shows the site, which payment card it is, what the nano says it buys, and the amounts it found on the page. **None of that is proof.** A dishonest page can say one thing and charge another, so only pay on sites you know.
- Your yes is for that page as it was. If anything on it changed since, nothing is typed and the nano asks again.
- The first time on a site, you also show that it's you, with your password or a passkey.
- **The security code isn't saved.** You enter it when you say yes. It's used once and forgotten.
- Some sites charge as soon as the card is entered, or keep it for the next time. After a payment, the nano asks before it clicks or types anything on that site for 30 days. It can't stop the site itself from charging again.
- If something breaks off in the middle, the nano tells you that nobody knows whether it was paid, and doesn't try again by itself. Look at the site or your bank first.

Many shops have the card fields in a frame from a payment company, and there a nano can't pay. The same goes for a number in several fields, for pages that change all the time, like one with a countdown, and for sites without https. It then asks you to pay in its browser yourself. A code from your bank or a CAPTCHA is always yours too.

What it gets to know:

- It sees the name you gave the card, the brand and the last four digits, never the number, the date or the security code.
- Nanocrew hides the number while it types, and takes it out of what the nano reads afterwards. While it types, nobody else sees the screen and nothing is recorded.
- **Known limit:** the site gets your card, as it does from you. If it shows the number later, for example in your account there, people in your space could see it on the live screen or on a video. If it shows it in another form, such as in a picture, in a frame from another site or in a file to download, the nano could read it.
- Never write a card number in a chat. A nano won't use it there, and it goes to your model's provider.

Cards aren't in [backups](backups.md), so enter them again after a restore. If you leave a space, your cards stay yours, and its nanos can't use them any more. To stop payments for every nano, block **Pay with your cards** in Settings, under Approvals.

Use a card with a low limit, or a virtual one that you can turn off.

## Good to know

- Logins are yours alone, also in a shared space. But everyone who uses a nano uses the same browser. Once it's signed in with your login, they can have it do things in your account. So only choose nanos you'd give that to.
- Changing the site of a login needs its password again, and deletes its key for codes.
- Deleting a login doesn't sign out a browser that's signed in. Sign out there, or reset the computer.
- Logins are encrypted, but [a backup](backups.md) holds them and the key to read them.
- To stop all of this for every nano, block **Sign in with your saved logins** in Settings, under Approvals.
