# What nanos' computers can do

Each nano has a computer: a Docker container of its own, with a folder called `/workspace` for its files. It comes with tools for code and documents, and a desktop. You don't have to set anything for that. The steps here are for whoever runs the install and wants something else. All settings go in [`.env`](configure.md), followed by `docker compose up --detach --wait`.

| What you want                                                            | What to set                                                         |
| ------------------------------------------------------------------------ | ------------------------------------------------------------------- |
| [Tools](#whats-installed), and [a desktop](#a-desktop)                   | nothing                                                             |
| [Internet access](#internet-access), and [a web browser](#a-web-browser) | nothing at a provider, `SANDBOX_NETWORK=bridge` on your own machine |
| [Smaller computers](#smaller-computers)                                  | `SANDBOX_MEMORY`                                                    |

## What's installed

- **For code:** Git, the GitHub CLI, Python, Node.js, nvm for other versions of it, Bun, a C and C++ compiler, and rustup, which gets Rust when a nano first needs it
- **For files:** libraries for Excel, Word, PowerPoint and PDF files, and for charts, and fonts for most languages, emoji and slides
- **For videos:** ffmpeg, and [HyperFrames](https://github.com/heygen-com/hyperframes) for titles and motion
- **For you and nanos:** the text editor `nano`, ripgrep, jq and SQLite

Each computer may use up to 4 GB of memory. None of it is set aside, so an idle one takes next to nothing. If builds or type checks are "killed", they ran out: set more, like `SANDBOX_MEMORY=6g`, and restart Nanocrew. Each nano gets it with its next command, once nothing is under way on its computer. Its files stay, but programs it left running stop.

No computer gets more than the machine it's on has. On a server with 4 GB or less, set less than the server has, like `SANDBOX_MEMORY=2g`, or one nano can use it all up. [At a provider](places.md), each computer has a machine of its own, and the provider says how large it is.

Docker doesn't work on a nano's computer, because it needs rights that nobody has there.

All of it is in one image, `ghcr.io/timborovkov/nanocrew-desktop`. It's about 1.2 GB to download, and 3 to 4 GB on the disk. Nanocrew gets it when it first starts, and [keeps it up to date](#keep-the-image-up-to-date). You can also [build it yourself](#build-the-image-yourself).

### Smaller computers

On a machine with little memory, give each computer less:

```sh
SANDBOX_MEMORY=1g
```

That turns off the desktop, and all the rest works. If your nanos don't use a browser, `SANDBOX_MEMORY=512m` is enough.

On a machine with little disk, `SANDBOX_IMAGE` takes any other image, like `debian:trixie-slim`. A nano then has only what's in there, and no browser.

## Internet access

At [a provider](places.md), computers have internet access, because each is a machine of its own with nothing of yours beside it. On your own machine they start out offline, so a nano can't install anything there. It can still [search the web and read pages](web-search.md), because Nanocrew does that for it.

`SANDBOX_NETWORK` decides it for every place: `bridge` turns internet access on and `none` turns it off. It counts for every command a nano runs, not only for the browser.

With internet access, a nano that was tricked by something it read could send out what's on its computer. To rule that out, use `none`.

> [!WARNING]
> With `bridge` on your own machine or server, nanos can also reach the machine they run on, everything on its private network and, on a cloud server, the metadata address `169.254.169.254`, which can hand out the server's credentials. [Block those first](server.md#nanos-with-internet-access) on a server, or anywhere else that matters, and use that network instead of `bridge`.

## A web browser

It's installed already, and works once the computers have [internet access](#internet-access) and at least 1 GB of memory each.

While the browser is open, you can watch it live in a nano's Computer panel. Click the picture to see it over the whole window. Take control, there or in the panel, to use it yourself, and hand it back when you're done. The nano waits meanwhile. It can also ask you to step in, for example to sign in or to solve a CAPTCHA. If you [give it a login](keychain.md), it can sign in by itself. Its model doesn't see your part, but it does see what's on the page afterwards.

A nano can fill in a whole form in one step, choose from lists, work in several tabs and upload files from `/workspace`. What the browser downloads goes to `Downloads` among the nano's files, up to 25 MB each. That includes what you download there while you have control.

The browser stays signed in, also after the computer slept or stopped. Resetting the computer signs it out everywhere. Before you sign in to anything, read [what a nano can do with that](security.md#the-browser).

If a nano's model can look at pictures, it sees pages as you do. Then it can also use what has no name in a page's code: a map, a drawing, a game, a calendar. It clicks at a point, drags, scrolls and types there. The chat shows the picture it went by, with the point marked, and so does the card when it asks you first. Models without that go by the page's text and controls. That includes models on your own server.

Commands can't get to this browser. A script that needs one, with Playwright or `agent-browser` for example, has to start its own, which isn't signed in to anything.

## Pictures among its files

If its model can look at pictures, a nano sees the PNG, JPEG, GIF and WebP files in `/workspace`: a chart it just drew, something it downloaded or a picture it made. So ask it to check how a chart turned out. Files can have up to 10 MB, and it sees the first frame of an animation.

The model's provider gets a smaller copy, without what a photo says about where it was taken. Only what shows in the picture goes along. That's sent with each step while the nano works on that message, and costs about as much as a page of text or two, depending on the model. A model that can't see says so. That includes models on your own server.

## Videos

Ask a nano to show you on video that something works, such as a website it built, or to record a demo or short clips for a guide. It records its browser, or its [desktop](#a-desktop) for native apps, while it goes through it. The video is then in the chat, to play or download as an MP4. It's 1280 by 800 pixels and has no sound, and pauses in which the nano thinks are cut out.

- A recording is five minutes long at most, and up to 23 MB. The newest 20 videos of each nano are kept, edited ones too, until you reset its computer.
- It ends when you take control, when the nano signs in with a [saved login](keychain.md) or pays with a saved card, and when the nano is done or waits for you. So nothing you or it type then is on a video.
- Otherwise everything on that screen is on it, for everyone in the space.
- To record its desktop, its model has to be able to look at pictures.

Nanos can edit their videos too. Ask for a shorter one, several joined into one, captions, a title or a zoom, or for a whole new video with moving text. The result is in the chat like a recording, up to 25 MB as MP4. Titles and motion take a nano a few minutes, because its computer draws each picture by itself. Nothing is sent anywhere for that. HyperFrames would report to its makers how it's used, and Nanocrew's image turns that off.

This needs an image from December 2026 or later. With an older one, the nano says so. [Get a newer one](#keep-the-image-up-to-date).

A video among a nano's files plays in its Computer panel too, up to 25 MB as MP4 or WebM.

## GitHub, GitLab and other tools

With [a browser and internet access](#a-web-browser), a nano can work in your repositories. Git and the GitHub CLI are there, and it can install others, such as GitLab's.

**For GitHub, one token can sign in all your nanos.** [Connect it once](connections.md#github), and turn on **Sign in git and gh with this token**. For anything else, or without a token, each nano signs in by itself:

1. Ask for what you want: "Clone my shop repository and fix the footer."
2. If the tool isn't signed in yet, the nano sends you an address and a code. Check that the address belongs to the service. Open it on your own phone or computer, enter the code, and allow it. The nano never sees your password.
3. Say that you're done.

Tools stay installed and signed in, also when the computer slept, stopped or was replaced. You sign in again only if you reset the computer, revoke the access, switch [where computers run](places.md), restore a backup, or if the service ends the login. Repositories are in `/workspace`, with the nano's other files.

Not every tool has a sign-in with a code. For one that opens a page instead, the nano can ask you to sign in in its browser. Don't send a password or token in the chat. Before you sign in to anything, read [what a nano can do with that](security.md#tools-that-are-signed-in).

If your image is from before commands and browser [were kept apart](#if-you-have-an-older-image), get a newer one first.

## Your own machines and servers

A nano can work on your other machines, for example over SSH. There are two ways, and both need [internet access](#internet-access).

**A server with a public address.** Ask the nano to make an SSH key and show you the public half. Add that to `~/.ssh/authorized_keys` on the server, for a user made for the nano. The key stays on the nano's computer.

**Machines that aren't open to the internet**, with [Tailscale](https://tailscale.com). It's off until you connect it, for each nano by itself.

1. In Tailscale's [access rules](https://login.tailscale.com/admin/acls), add a tag such as `tag:nano`, and say which machines and ports it may reach. Many networks have a rule that lets every device reach every other. Change that one first, or the nano can reach everything.
2. Make an [auth key](https://login.tailscale.com/admin/settings/keys) with that tag. Leave Reusable off, because it only has to work once.
3. In the nano's Computer panel, press Connect under Tailscale and enter the key. Nanocrew doesn't keep it, and refuses one without a tag.
4. Tell the nano what to do: "Look why the disk on `shop` is full." It still needs a way to log in there, with its public key as above or with [Tailscale SSH](https://tailscale.com/kb/1193/tailscale-ssh).

The nano is a device of its own in your network. Nothing there can connect to its computer. `ssh`, `scp`, `rsync` and Git over SSH find your machines by name, and other programs can use the proxy at `socks5h://127.0.0.1:1055`. The nano's browser and its other tools for the web don't go through it.

While a nano works on something, its commands over SSH share one connection to each machine, so only the first has to sign in. If you add its user to a group meanwhile, that counts once the nano signs in again, with its next message or after `ssh -O exit NAME`.

It stays connected when the computer slept, stopped or was replaced. It ends when you press Disconnect, reset the computer, switch [where computers run](places.md) or leave the space, and it isn't in backups. The device can stay in Tailscale's list after that. Remove it there. Before you connect one, read [what a nano can do with that](security.md#your-own-machines).

If Connect says that the image is too old, download or build it again.

## Your own computer

A nano can run commands on your Mac or Linux computer, as you, with your files and programs. It's off until you connect one, and then only for the nanos you pick. It can't use the screen, the mouse or your browser there.

Connect only a computer you'd trust the nano with, and read [what can go wrong](security.md#your-own-computer) first. For work that runs while you're away, make a user of its own on it.

1. In Settings, under My computers, press Connect a computer. It shows the commands for each step.
2. On that computer, open a terminal as the user whose files the nano should work with, and download the program. The command only keeps it if its checksum is right.
3. Run `nanocrew-link connect` with the address you open Nanocrew at, and paste the code from the page. It works once, for ten minutes.
4. Start it with `nanocrew-link install`, which also starts it with every login, or with `nanocrew-link run` until you close it.
5. Pick who may use it. The computer's note tells your nanos what's on it.

The program is in the release of your version of Nanocrew, beginning with 0.3.0. If you run Nanocrew from its source, build it with `cargo build --release --manifest-path link/Cargo.toml`.

**It connects out only.** Your computer opens one connection to Nanocrew, so no port has to be open on it, and it can be anywhere that reaches Nanocrew's address. If that begins with `http://`, connect only in a network you trust. The program refuses such an address on the public internet.

**Who's asked.** You see each command with the computer, its user and the folder, and say yes before it runs, in every mode. If you turn off "Ask me before each command", a model checks each one and asks you when it isn't sure, also on Never ask. On Ask you're still asked each time, and so you are when a mail, a webhook or GitHub started the work. A rule that blocks commands counts there too, and none allows them for good.

**Where it works.** In a nano's own chat with you and in your routines. Not in groups, not for subagents, and not when another nano asks.

**Stop it.** Stop in the chat ends what runs there. On the computer, `nanocrew-link stop` ends everything, and nothing starts again until `nanocrew-link resume`. If the connection is gone for two minutes, the program ends all commands by itself. `nanocrew-link status` says how it is, and the program keeps a log of each command.

**Remove it.** Press Disconnect in Settings, and run `nanocrew-link uninstall` on the computer. It never updates itself: to get a newer one, download it again.

**Backups** have the list of these computers. A restore only keeps those that the same install still has. Connect others again.

## A desktop

The desktop is for you and the nano: its files, a terminal, a text editor, and LibreOffice for documents, tables and slides. If its model can look at pictures, the nano clicks, types and opens files there by itself, and you can watch. It can also start an app it works on there, such as one built with Electron, and try it out.

Each of its [subagents](using.md) that needs a desktop gets one of its own, so several can try out programs at once. Open the subagent in the chat to watch. It closes with everything on it once the subagent is done. Subagents can't ask for your OK, so they only get one if you always allow using the desktop, or on Never ask.

Computers with less than 1.5 GB of memory have no desktop. At a provider, its button shows up once the computer has been started.

In a nano's Computer panel, press Desktop under the screen, then Open desktop. The nano waits until you hand it back. Everyone in the space can watch while nobody has control. What you left open stays open until the computer turns off, which also happens when someone stops the nano. Save your work, or it's lost then.

> [!WARNING]
> **Never sign in to anything on the desktop.** Everything a nano runs can see it, and what you type there. That's also why it has no web browser. The nano's own browser stays apart: nothing on the desktop can get to it.

## A terminal

In a nano's Computer panel, press Terminal to run commands yourself, in the same folder and as the same user as the nano. That turns the computer on. The nano goes on working meanwhile, and what it installed or signed in to is there for you too.

- Each time you open one, it's a new shell. What you started in it ends when you close it, when you type nothing for 30 minutes, or when the computer turns off. Stopping the nano can turn it off too.
- If you lose the connection, because your laptop sleeps or your phone changes networks, the terminal waits for you for 10 minutes. It connects again by itself and shows what you missed. A program that says a lot stops until then. Loading the page again ends the terminal, and so does restarting Nanocrew.
- To keep something going after that, start it with `setsid`, such as `setsid ./server > server.log 2>&1 &`. It ends with the computer.
- Everyone in the space can open one. Nobody else sees yours, and Nanocrew doesn't save what's in it.
- Your GitHub connection isn't in it, only in the nano's own commands.

> [!WARNING]
> **Never type a password in a terminal.** Everything a nano runs can see what you type there.

It needs an image that [keeps commands and the browser apart](#if-you-have-an-older-image).

## Keep the image up to date

With `ghcr.io/timborovkov/nanocrew-desktop` there's nothing to do. There's a new version when we add something, and every Monday with Debian's security updates. Nanocrew asks once an hour, downloads it, and moves each nano to it as [below](#when-a-computer-is-replaced). If it can't ask, nanos go on with what they have.

To choose for yourself when that happens, name one version by its digest: `ghcr.io/timborovkov/nanocrew-desktop@sha256:…`. Nanos then stay on it until you name another one.

An image of your own that's based on one of ours is kept up to date in the same way, if its name says where it's from, like `ghcr.io/you/computer`, and anyone can download it. For any other image, a nano keeps the version its computer first had.

### Build the image yourself

In your copy of this repository:

```sh
docker build --pull --no-cache --tag nanocrew-desktop docker/computer
```

Then set `SANDBOX_IMAGE=nanocrew-desktop`. This only works with computers on this machine, and Nanocrew can't update such an image. So build it again now and then, to get security updates, and after you update Nanocrew.

## When a computer is replaced

A nano gets a new container when its image or one of the settings above changes, and once after some updates. That happens the next time it uses its computer. If a command is still running there or someone controls the screen, it waits for that, unless `SANDBOX_NETWORK` changed. Files in `/workspace` are kept, and so is the nano's home folder, with the tools it installed and what they're signed in to, and its connection to Tailscale. With another image than ours, only `/workspace` is.

For a new image, it goes on with the old one while the new one downloads, and moves once nothing runs there any more, or after a day. Whatever still runs then is stopped, such as a server a nano left on. Nanocrew deletes the versions of our images that no computer uses any more. Other settings count right away, and so does an image that [keeps commands and browser apart](#if-you-have-an-older-image) for the first time. A computer from before Nanocrew kept the home folder moves right away too.

Resetting a computer, in its panel, deletes all of it.

## If you have an older image

`nanocrew-desktop` replaces the images `nanocrew-computer` and `nanocrew-browser`, which can no longer be downloaded. If `SANDBOX_IMAGE` names one of those, take it out of `.env`.

An image from before commands and browser were kept apart lets programs on the computer see and use the browser, also while you type. Nanocrew tells you so before you take control. To move, [use the published image](#keep-the-image-up-to-date) without a digest, or build yours again.

After that, commands no longer run as root, `pip` and `npm` install into the nano's own home folder, and every nano's browser is signed out once.

Going back to a Nanocrew from before that with the new image leaves nanos unable to change their files. So go back to the older image first.
