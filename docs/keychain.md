# Let your nanos sign in to websites

Save a login in Settings, under Apps > Keychain, and a nano can sign in with its browser by itself. It never sees the password.

Its computer needs [a web browser](computers.md#a-web-browser).

## Save a login

- **Site** is the page you type the password on. Some services have an address of their own for that, such as `accounts.example.com`. The login works there and nowhere else, not even on a site under it.
- **Key for codes** is for sites with a second step. It's the key a site shows when you set up an authenticator app, as text or as an `otpauth://` address, and not one of the codes. With it, a nano can enter the codes too. Then both steps are in one place, so leave it out for accounts where that matters to you.
- **Who may use it** is no nano at first. Choose some, or all of yours.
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

## Good to know

- Logins are yours alone, also in a shared space. But everyone who uses a nano uses the same browser. Once it's signed in with your login, they can have it do things in your account. So only choose nanos you'd give that to.
- Changing the site of a login needs its password again, and deletes its key for codes.
- Deleting a login doesn't sign out a browser that's signed in. Sign out there, or reset the computer.
- Logins are encrypted, but [a backup](backups.md) holds them and the key to read them.
- To stop all of this for every nano, block **Sign in with your saved logins** in Settings, under Approvals.
