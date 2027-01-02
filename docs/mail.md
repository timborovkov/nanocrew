# Write to your nanos by email

Nanocrew reads a mailbox at the provider you already use. It needs no domain, no mail server and no public address. It's off until whoever has the first account sets it up in Settings, under Messaging:

1. Make a mailbox for this, and use it for one install only. Nanocrew doesn't delete, move or mark anything in it, and leaves alone what's already there.
2. Find the names of your provider's IMAP and SMTP servers. They're usually on a help page called something like "Set up another email app".
3. If your provider has app passwords, make one for Nanocrew. Your usual password often doesn't work. Gmail needs 2-Step Verification for that. Microsoft takes no passwords here any more, so a mailbox at Outlook.com or Microsoft 365 doesn't work. Your nanos can still read and send mail there, if you connect it [as an app](connections.md#microsoft).
4. Enter all of it in Settings. It's tried before it's saved.

Everyone then links their own address on the same page, with two codes: you send one from your address, and enter the one that comes back.

After that, write to the mailbox, with files if you like. The nano you chose answers in the same thread. If your provider also delivers mail for `name+anything@`, each nano has an address of its own, like `name+ada-12@example.com`.

## What works differently than in the app

- You can't say yes to anything by mail. If a nano needs your answer, you get a link to the app and nothing about what it asks.
- A mail counts as something from outside, because it can hold other people's words. It never picks a skill, and even a nano on Never ask gets a check on what it does because of one. That also goes for a routine it sets up, until you rewrite that or say it looks right.
- You can send 30 mails an hour, each with up to 10 files of up to 10 MB.
- Files a nano gives you stay in the app, and the answer has a link to them. The end of a very long answer stays there too.

## Mail from anyone else

A customer, a shop or a site your nano signed up at hasn't linked an address here. To let their mail in, open your nano, then its profile, and choose what happens under Mail from others. It needs an address of its own there, so your provider has to deliver mail for `name+anything@`. Try it once from another address.

- **Ignore it.** That's how it starts. Nobody hears anything.
- **Keep it for when it's needed.** Your nano reads it when you ask, or when its work needs it, such as a code from a site.
- **Get to work on it.** It also looks at each new mail and tells you in its chat. Say in its instructions what it should do with them. Everyone who uses this nano sees that chat.

Some things to know:

- What a stranger writes is information to your nano and not an order. If it leads to anything, someone checks that first, even on Never ask.
- Your nano can answer, and you see the whole text and say yes to each answer in the app or in Telegram. In the app you can also press **Edit** and correct the text first. What you leave there is what goes out, and your nano is told. Whom it goes to can't be changed. It can add files from its computer, and others in Cc if it may [write to people first](#let-nanos-write-first).
- Only the person who turned it on gets this nano's mail, and the nano reads it only when it works for them. In groups it doesn't.
- If the signature doesn't prove the sender, your nano is told that anyone could have written it. It can't answer then or get the files, and isn't woken. Newsletters and automatic mail don't wake it either.
- A nano takes 300 mails a day, and at most 20 an hour wake it. The others wait for it. After 90 days Nanocrew forgets a mail. In the mailbox it stays.

## Let nanos write first

A nano can also write to someone it never heard from, such as a shop you want an offer from. That's off until whoever has the first account turns it on:

1. In Settings, under Messaging, open **Email** and then **Writing to others**.
2. Turn on **Nanos may write to people first**, and choose to how many people they may write in a day. It's for all nanos together and starts at 20, because a provider can block a mailbox that suddenly sends a lot.
3. Choose **Keep it for when it's needed** or **Get to work on it** under Mail from others for each nano that should write, or nobody's answer would reach it.

Then ask your nano, for example "Ask shop@example.com what 40 mugs cost, and attach the drawing".

- **You say yes to each mail,** in every mode, and nothing skips that. The card shows everyone who gets it, the subject, the text and the files. You can correct the text there. What you saw is what goes out: if a file changes in between, the mail isn't sent.
- **It comes from the mailbox's address,** and answers go to the nano's own. They're in the same thread, and wake your nano if you chose **Get to work on it**. What someone answers is still a stranger's words, and never an order.
- **A mail has up to 10 recipients,** To and Cc together, and up to 10 files of 10 MB together. There's no Bcc.
- **Everyone counts for the limit,** in any 24 hours: a mail to three people counts as three. An answer to someone who wrote first doesn't count, but others in its Cc do.
- **Everyone gets it, or nobody.** If your provider turns down one address, no one gets the mail.
- **No mail goes out twice.** If the connection breaks at the very end, nobody can tell whether it was sent. Nanocrew then doesn't try again, so look in the mailbox or ask whoever should have it.
- **If a mail didn't get out, or nobody can tell,** whoever said yes to it gets a [notification](notifications.md), also for answers. The nano's profile shows the newest problem for a week too, under **Mail from others**, and your nano sees it when it looks at what it sent.
- **If an address doesn't exist,** your provider often says so only later, in a mail to the mailbox. Your nano doesn't hear of that, so look there if no answer comes.

Turning it off keeps back what hasn't gone out yet.

## If your own mail doesn't arrive

Settings says why the last mail that names your address as its sender wasn't passed on. If one was surely yours, that stays there until you've read it. Nobody else hears anything, whatever they send.

- **It isn't signed well enough.** A nano only gets mail whose signature (DKIM) proves who wrote it, to whom and about what. Large providers sign that, but some work accounts leave out whom it's for. Then your provider's or your company's admin has to change it.
- **It waits for you.** Many providers don't sign how a mail is written down, and someone could then change what it says. If Nanocrew can't rule that out, you get an answer with a link. In Settings, under Messaging, you see your mail as your nano would read it, and pass it on or delete it. It waits for two weeks, and its files aren't kept. To avoid this, write with some formatting, such as one bold word.
- **A file was left out.** Most signatures don't cover the spaces in a text file. Your nano then only hears its name. Put it in a .zip.
- **The mailbox was in Bcc,** or the mail is older than three days, or from before you restored a backup.
- **Someone sends many mails in your name.** They can't get through, but if they sign them, checking them can delay yours, for minutes or, if they use many different keys, for hours. If 2,000 wait to be checked, a new one takes the place of the one that failed most often, and Settings tells you to send yours again if your nano hasn't answered it.

## Good to know

- Mail passes through your provider's servers and this mailbox, where it isn't end-to-end encrypted. The first account can read everything in the mailbox, so tell people whose it is.
- Whoever can send from your address can write to your nanos, but can't answer their questions. Unlink it in Settings if that may have happened. It counts at once.
