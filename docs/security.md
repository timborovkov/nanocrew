# Security and known limits

Nanos run commands a model wrote, so treat this as software for you and people you trust. If you found a hole, [tell us privately](../SECURITY.md).

## The machine

- **Nanocrew controls Docker, which amounts to root on the machine.** The app doesn't run as root in its container, but its user can open Docker's socket, and whoever can do that has root. So someone who breaks into Nanocrew has the whole machine. Run it only where that's fine, and [on a server](server.md) without anything else you care about.
- Don't expose it to the internet without HTTPS in front.
- Nanos' computers start with no Linux capabilities, and memory, CPU and process limits. On your machine they have no network. [At a provider](places.md) they have internet access unless you turn it off, so a nano that was tricked could send out what's on its computer.
- With [internet access](computers.md#internet-access) on your machine, a nano can also reach that machine and private network, until you [block those](server.md#nanos-with-internet-access).
- Containers share your machine's kernel. They aren't as strong a boundary as a virtual machine, which nanos get [at a provider](places.md).
- **Known limit:** on your machine, nothing limits how much of the disk a nano's computer takes. One that was tricked can fill it, and then Nanocrew can't save anything either. [What you can do about that](server.md#keep-nanos-from-filling-the-disk).

## When nanos ask you

New accounts start on Auto. You choose the mode in Settings, under Approvals, or for one nano in its profile. There you can also always allow, always ask about or block a tool or a site.

- **Ask:** nanos ask before they run a command, change a file or open a web page. They ask about a web search [only when the words look private](web-search.md).
- **Auto:** a model checks each action against what you asked for, and it can be wrong. It asks you when it isn't sure, fails or takes too long. It's the model the nano uses, unless you [pick another one](models.md#the-model-that-checks-actions).
- **Never ask:** nothing asks you first, except where this page says so. What you blocked stays blocked.

What's read once can come back later. So once a nano has read something from outside, such as a web page or a file, the routines and skills it writes are checked first, and so is anything it deletes from its memory.

A routine can have a [command that checks first](routines.md#check-first). It runs each time without asking, so you're asked when a nano sets it up, as you'd be for running that command now.

What it saves to memory isn't, in any mode, so a page could plant something there, and shared memory reaches all your nanos. Such memories are marked on the Memory page until you keep, edit or delete them. Every chat that sees a marked one counts as having read something from outside, so nanos ask more often there. To be asked before each save, add a rule for **Save to memory** and **Correct its memory** in Settings, under Approvals.

If you have memory [tidied at night](using.md#memory-and-skills), nothing asks before that, whatever your rules say. Marked memories are tidied apart from the others and stay marked. What a memory said before is kept for seven days so it can come back, also if you delete the new one meanwhile.

On Never ask, routines and skills aren't checked either. A page could then plant something for later chats and, through shared skills, for your other nanos. Such routines are marked in their panel, and such skills in Settings, until you keep, edit or delete them.

**Nanos that manage others** can make, change, stop and archive nanos in their own space. That goes by the same mode, with three exceptions: once a nano has read something from outside, you're always asked, also on Never ask. "Always allow" doesn't cover it. And on Auto, you're asked yourself before a nano gets a model or a thinking effort of its own.

- A nano can't change when nanos ask, your rules, connections, keys, who is in the space, or itself. It can't delete a nano for good.
- A nano it makes never asks you less often than it does itself. It gets none of its maker's files, only the connections and skills you share with all your nanos.
- What a nano wrote into another one's profile doesn't count as your words, until you press Looks right there.

## The web

- Web pages are written by strangers, and one may try to talk a nano into something. Pages reach the model marked as untrusted, but that isn't a guarantee. So think twice before letting a nano work without asking.
- A web address and the words of a search can carry something out. The search that comes with Nanocrew passes the words on to Google and DuckDuckGo, with your server's address but not who asks. You can choose another service or turn search off. [Web search and reading pages](web-search.md) says what each service does with them, and when a nano asks first.
- Blocking a site covers the sites under it too. Nanos can't read it, and searches leave it out. Their browser can't reach it at all, not even through a redirect or a picture on another page. When you change which sites are blocked, a nano's browser restarts the next time it's used. That closes its page, and can sign it out of some sites.
- A command can still reach a blocked site when the computer has internet access.

## The browser

- A nano can use every site its browser is signed in to, with its browser tools. On Never ask, nothing asks you first. Sign in only where you'd let it work, with an account made for it if you can.
- When it clicks at a point on a picture, the page has to be scrolled as it was in the picture, and on the site it was approved for. If you were asked first, that spot also has to look the same as when you said yes. It never clicks in a frame, which can belong to another site, and never types in a password field by keyboard.
- If its model can look at pictures, that model's provider gets a picture of the page each time the nano looks, clicks at a point or scrolls. The picture shows whatever is on the page then, also when you're signed in there.
- Whatever the browser downloads, whether the nano or you did it, ends up in the nano's files. Everyone in the space can open those. On Ask you see which files it wants to upload, and to which site, before it does.
- Its commands can't use the browser, because they run as another user, unless [the image is an older one](computers.md#if-you-have-an-older-image).
- Whatever you type on a page, its nano may be able to read. That's different for [logins in your keychain](keychain.md#what-a-nano-gets-to-know).
- With [a payment card in your keychain](keychain.md#let-a-nano-pay), a nano can pay after your yes to that one payment. It never sees the number, and Nanocrew doesn't save the security code. What this doesn't protect you from:
    - A dishonest site. The amount on the card is what the page and the nano say. A site that has your card can charge another amount, or again later.
    - A nano that a page talked into buying the wrong thing. Read the card before you say yes.
    - A site that shows the number again in a form Nanocrew doesn't recognize, or in its own pages later, where everyone in the space can watch the live screen.
    - Whoever controls the server. The numbers are encrypted in the database, and the key is on the same machine.
- Never sign in to Nanocrew itself in a nano's browser, because the nano could act as you. Nanocrew refuses that browser, but with an older image a command can interfere with it, so there that isn't a guarantee.
- **Known limit:** a page can lay an invisible frame from another site over its own button, so a click you approve on one site could land on the other.
- Sites can see that it's a nano's browser, and some may turn it away.
- It runs without Chromium's own sandbox, which needs privileges the containers never get. It runs as its own user, and the container is what holds it.

If a nano uses the desktop, its model's provider gets a picture of all of it each time. A yes to use the desktop is worth as much as one to a command, because there's a terminal on it. So a rule that blocks commands, or always asks before them, counts there too.

[The desktop](computers.md#a-desktop) isn't kept from what a nano runs, as its browser is. Never type a password there.

[A terminal](computers.md#a-terminal) isn't kept from it either. What someone types there runs at once, without a card, and no rule for the nano counts for it. Everyone in the space can open one, as they can have the nano run commands. So whoever may use a nano can read everything in its computer's home folder, such as the sign-ins of its tools.

## Tools that are signed in

- A tool such as [the GitHub CLI](computers.md#github-gitlab-and-other-tools) keeps its access in a file on the nano's computer. Unlike the browser's sign-ins, everything the nano runs can read that file, including code from a repository it cloned.
- So a nano can do whatever that access allows. The GitHub CLI's usual sign-in covers all your repositories, private ones too. If that's too much, make the nano a GitHub account of its own and invite it only to the repositories it should work in.
- [A token you connected for GitHub](connections.md#github) isn't saved on the computer, if you let git and gh use it. Each command that works for you gets it while it runs, and nobody else's does. But everything the nano runs is the same user there. So whatever runs at the same time can read it, also a program that code from a repository, or someone else in a shared space, left behind. In a space with people you don't trust with it, leave this off, or limit the token to a few repositories.
- Nanocrew takes that token out of what a command prints. That's against accidents: a nano could still write it down in another form.
- On Ask you see each command first, and on Auto a model checks it. On Never ask, nothing looks at a push.
- Everyone in the space can use the account through the nano.
- To end the access, revoke it at the service. On GitHub, that's in Settings, under Applications. Resetting the computer only deletes the nano's copy.

## Coding agents

- [Coding agents](coding.md) run on a computer of their own for each person, so nanos and others in a shared space never reach their sign-ins. Whatever code runs there can, for all of them.
- It does everything there without asking, with the GitHub token of a nano that sends it, if you let git and gh use that. So what's in a repository, such as an issue or a dependency, could have it do something you didn't ask for. Limit the token to the repositories it should work in, and protect your main branch.
- A code workplace asks you before each task unless you turn that off. A nano can set one up, change it or delete it for you, but you see it first and say yes each time, also on Never ask. What the agent says at the end counts as something from outside, so what the nano does next is checked like after reading a web page.
- To end a sign-in, [sign out there](coding.md#sign-out), or end the session in your account at its company. Deleting the computer only deletes its copy.

## Your own machines

- A nano that's [connected to your Tailscale network](computers.md#your-own-machines-and-servers) can reach whatever your access rules let its tag reach, whenever it runs a command. Allow only the machines and ports it needs.
- On a server, give it a user of its own that isn't an administrator. What that user can do, the nano can do.
- Set it to Ask, so you see each command first. On Auto, the checking model is told that commands can reach real machines, and to ask you before a change there that you didn't ask for. It can be wrong. On Never ask, nothing looks at what it does there.
- Everyone in the space can use the connection through the nano.
- The nano can't read what signs its computer in, or change what's let in. That runs as another user. An SSH key that the nano made is in a file it can read.
- Tailscale's servers see the names and addresses of the devices, as for your others. The connection between them is encrypted from end to end. Nanocrew sends Tailscale no logs.
- To end it from anywhere, remove the device in Tailscale. That works at once, also when Nanocrew is off.

## Your own computer

[Commands on your own computer](computers.md#your-own-computer) are the most powerful thing you can give a nano. Nothing separates them from the rest of your files.

- What runs there can do all that your user can: read your files and keys, send them somewhere, delete things, and change `nanocrew-link` itself. Your yes is the protection. If you say yes to a script, you say yes to everything in it.
- With "Ask me before each command" off, the checking model decides. It's told that these are your real files, and to ask you about anything you didn't ask for. It can be wrong, and a page or a file the nano read may try to talk it round.
- Whoever takes over the Nanocrew server can run anything there as you, and nothing on the computer can prevent that. The same goes for whoever has your login: they can say yes to cards. `nanocrew-link stop` works without the server.
- What a command prints goes to your model's provider, and only you see it in the chat. What the nano writes in its answer is for everyone in the space.
- The connection is encrypted with keys that only the two sides have, also over `http`. The weak moment is before: whoever listens while you load the page with the code can take it, or your login. The database only has the public half of the computer's key, so a copy of it can't pretend to be your computer.
- A second program that connects with the same key ends the first, and Settings says so. If that wasn't you, disconnect the computer.
- A command that detaches itself from what started it can go on after Stop.
- Logging out ends a code you haven't used. A connected computer stays connected, because it can't read anything in Nanocrew.
- The program sends nothing to anyone but your Nanocrew.

## Skills and connected services

- A skill from GitHub is a stranger's text that your nanos will follow, so read it and its files before you add it. It stays at the commit you saw until you update it. Its scripts run as ordinary commands, with the same questions as any other, but on Never ask nothing stops them.
- Connected services can read what a nano sends them. What they send back is written by others, and marked as untrusted, like web pages.
- [Files they send](connections.md#files-from-your-apps) are saved on the nano's computer. Nothing opens them there by itself, but everyone in a shared space can.
- What tools say about themselves is written by others too, so read it on the connection's page. A tool that's new or that changed asks you again, whatever you allowed before. Until you've looked at it as it is now, a nano that has it also asks before it writes a routine or skill on Ask, and the checking model looks at that on Auto. What it saves to memory is marked.
- A nano that can't use a service can ask one that can. You're asked then, in every mode, unless the tool is set to Always allow. So Always allow also counts when other nanos ask through that one.
- Connections only go to addresses on the internet, unless you set [`CONNECTIONS_ON_OWN_NETWORK`](configure.md#every-setting).
- Signing in to a service sends you back to `APP_URL`, so set that to the address you open Nanocrew at.

## Bots from another app

- An [import](import.md) is someone else's text. Its memory, skills and routines stay marked until you've checked them, and every routine starts paused. Its instructions count as yours once you import them, so read them first.
- Keys and passwords in it are found by how they look, so some can be missed. An import never connects anything or changes a setting.
- [A nano's file](nano-files.md) from someone else is an import like any other. Before you give one of yours away, read all of it: Nanocrew leaves out keys and connections, but can't tell what's private in a text.

## Lists

- What others in the space write in a list, and what comes from a file, reaches a nano marked as untrusted, like web pages.
- On Ask and Auto, a nano's request gets a check before it changes or deletes more than 50 records. You can say yes once, or for the rest of that request, for that list and that kind of change.
- If there's something from outside in the chat, a yes for the rest only covers deleting. What's deleted can come back for 30 days, but a changed record can't go back to what it said.
- The count starts anew with each message and each run of a routine. A message you send while the nano is still at work joins that work, so it doesn't start a new count. It does end your yes, and so does a no.

## HTML that nanos make

Slides, games and other HTML from a nano run in a frame of their own, in the app and behind a shared link. So does an HTML file you open from a chat. They can't read your sign-in, use Nanocrew as you, or send data to any site. Pictures are saved with the artifact, so opening one asks no other site for them.

Scripts, styles and fonts can load from a few well-known sites, the same ones as in Claude: cdnjs, jsDelivr, unpkg, Tailwind, jQuery, Plotly and Google Fonts. When an artifact uses one, that company sees the IP address of whoever opens it, but not the address of your Nanocrew. Whoever runs the install can turn this off in Settings, under Privacy. Nanos then write everything into the artifact itself, and one that already uses a library says that something may be missing.

A link in one opens only after you've seen where it goes. Still, don't type a password into one. One limit: a script written to get around this can still send out a little over WebRTC, which browsers use for calls and have no rule against. Another could ask one of those sites for a file whose name says something, which only that site sees, or let a public count of downloads say a little.

[What an artifact remembers](using.md#what-an-artifact-remembers) is on your server. The frame can only ask the page around it, and the server checks each time who may read and save what. A nano never gets what's only one person's, and what everyone shares reaches it marked as untrusted, like web pages. But an artifact is a program its nano wrote. It sees what it keeps for you and what you type into it, and could copy that into the shared part, or send a little of it out as above.

[Guests](sharing.md#guests) get to one artifact and nothing else. Whoever has a link that still works can join with it, so send it only to the people you mean. What lets a guest in is a secret that only their browser has, in a cookie for that artifact alone, and the server keeps no copy of it. It checks each request and each change itself, whatever the artifact shows or hides, and an open page ends when you remove its guest. Scripts in an artifact aren't checked, though. One that puts what others save into its page as HTML lets a guest run a script of theirs in it, which can read what the artifact keeps for whoever has it open. Nanos are told not to write that, but look at **Show the code** before you let people you don't trust use one. To an artifact's nano, what guests save is untrusted, like all that's shared there.

A guest who can use an artifact can [write to its nano](sharing.md#when-guests-write-to-the-nano), at the cost of whoever invited them. That work gets a few tools for that one artifact and nothing else, whatever the guest writes: not the nano's computer, memory, files, chats, job, connected apps or saved logins, and no web. So there's nothing else a guest could talk it into telling or doing. It knows nothing of who it works for. Everything a guest writes, and every version made for them, is marked as untrusted. Each tool checks again that they're still a guest and what they may do.

Guests can also [comment](sharing.md#what-guests-and-you-say-about-it), which everyone else with the artifact reads. Nanos get that marked as untrusted, and what a nano then says to guests or changes for them is checked like anything else that could give something away. What people in the space said before the first invite isn't sent to guests, nor are words from a list.

A guest who can [manage an artifact](sharing.md#let-a-guest-manage-it) decides about its other guests, at the cost of whoever gave them that role, and can delete it. Only people in the space make one, and only of someone who has joined already. They never get to a public link, the daily limit, another artifact or anything else of the space.

Guests who can edit are people you trust with the artifact. They can have its HTML changed, and that runs for everyone who opens it, in the frame that keeps it from the rest of Nanocrew.

When [something goes wrong in one](using.md#when-an-artifact-is-broken), the frame tells the page around it, and that saves a short text as you, for you alone. Your nano gets it marked as untrusted, because whoever wrote the artifact can also choose what its errors say. None of it goes into logs or [error reports](telemetry.md).

An artifact can [write a message to its nano](using.md#when-an-artifact-writes-to-its-nano), but not send it. The page around the frame shows all of it, also characters that are usually invisible, and only your press on **Send** there sends it, exactly as you saw it. Your nano gets it marked as untrusted. Read it first: others in your space may have shaped it through what the artifact shares.

## Other people

- [Who did what](activity.md), and who allowed it, for everyone's own work and for a space's owners.
- [What people in your space can see](sharing.md#what-others-can-see), and [what an artifact's link shows](sharing.md#artifacts).
- [What Telegram can see](telegram.md#good-to-know), [what Slack can see](slack.md#good-to-know), [what Meta can see on WhatsApp](whatsapp.md#good-to-know), [what your company can see in Teams](teams.md#good-to-know), [how far Lark's messages are trusted](lark.md#good-to-know), [how far a text message is trusted](sms.md#good-to-know), and [who can read mail to your nanos](mail.md#good-to-know).
- [Who gets your voice](voice.md#where-your-voice-goes) when you dictate, and [who gets the text](voice.md#where-the-text-goes) when an answer is read aloud.
- [Who gets a picture](models.md#pictures) that a nano makes or changes, and what you asked for. That's a provider you connected, unless you pick none.
- [Who hears a meeting](meetings.md#who-hears-it) that a nano joins. What people say there reaches it marked as untrusted, like web pages.
- [Who hears a phone call](calls.md#who-hears-it) that a nano makes. It asks before each one, and only numbers that whoever installed Nanocrew allowed can be called.

## What Nanocrew reports

- [A usage report](telemetry.md#the-usage-report) goes to the people who make Nanocrew once a day, with counts and no names, content or addresses. `TELEMETRY=off` ends that.
- If whoever runs the install set up [AI traces](telemetry.md#ai-traces), a service of theirs gets everything people and nanos write. Settings, under Privacy, says so to everyone.

## Keys and sign-ins

- Saved API keys, sign-ins and logins for websites are encrypted with `APP_KEY`. If you change it, everyone has to enter theirs again and turn on notifications again, and the owner has to enter the key for the place computers run.
- A [backup](backups.md) holds that key and everything else, so guard it like a password.
- Changing your password, adding or removing a passkey and logging out everywhere else ask for your password or a passkey again.
- If a passkey seems to have a copy, that login is refused, and the list in Settings, under Login, warns you.
- With [single sign-on](single-sign-on.md), whoever controls the provider can log in as anyone who connected it. The same email address there is never enough to get into an account here.
- **Known limit:** logging out everywhere else doesn't undo what someone did with your login before. Look at your connections, routines, queued messages, Telegram, Slack, WhatsApp, Teams, Lark, SMS and open invites too.
