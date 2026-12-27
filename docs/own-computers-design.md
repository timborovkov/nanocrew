# Design: your own computers

A proposal from 27 December 2026. Step 1 is built since, and [the guide](computers.md#your-own-computer) says how to use it. Steps 2 and 3 aren't.

You connect a Mac or a Linux machine that's yours. A nano you picked can then run commands there, and later use its browser and apps. A small program on that computer connects out to Nanocrew. Nothing connects in.

## What's for you to decide

1. **Build step 1?** That's commands on macOS and Linux, without any screen control. I recommend yes. It doesn't depend on Cua Driver.
2. **May a nano ever run something there without asking you?** Every computer starts with "Ask me before each command" on, and that wins in every mode. I recommend that turning it off never means unchecked: on Auto and on Never ask, the checking model looks at each command and comes to you when in doubt.
3. **Which nanos may use a new computer?** Elsewhere in Nanocrew, all nanos are on for anything new. I recommend none here, until you pick them.
4. **An Apple developer account**, which costs a yearly fee. Step 1 works without one. Step 2 needs it, because macOS ties screen permissions to a signature.
5. **Cua Driver.** On this Mac, with macOS 14.5, it crashed on most kinds of background input. I recommend that we test it again on a newer macOS before step 2, and don't build on it until that passes.

## What I tested

Cua Driver 0.87.0, on an Apple silicon Mac with macOS 14.5. I used TextEdit and Chromium 156 with new, empty profiles, and limited the driver to those two apps.

### Measured

| Question                                     | Result                                                                                                                                                                                                                                                                               |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Does it leave the mouse and focus alone?     | Yes, in every action that worked. Typing in TextEdit, and pressing, typing and choosing in a web page, all worked while another app was in front.                                                                                                                                    |
| Does background input work?                  | **Only partly.** Menus, keyboard shortcuts and clicks at a place in the picture crashed the driver. Typing in a web page arrived, and the driver crashed soon after. That's 7 crashes, all in the same private Apple function, `SLPSPostEventRecordTo`. One plain Return key worked. |
| Does it tell apps and windows apart?         | Yes. It listed two TextEdit windows by title and typed only in the one behind. It also read windows on another desktop space.                                                                                                                                                        |
| How good is the text next to the picture?    | Good for normal controls: names, values and which button belongs to which row. TextEdit took 0.3 seconds, and a small web page 2.2. A drawn button was only "image", so that needs the picture.                                                                                      |
| Are passwords hidden?                        | In the text, a password field showed only dots. Its length can be seen.                                                                                                                                                                                                              |
| Can an app be left out?                      | Yes, by naming the apps it may use. Finder, Calculator and the whole screen were refused.                                                                                                                                                                                            |
| Can a private window be left out?            | Not by itself. It read and pictured an incognito window like any other. Only the window's title said so.                                                                                                                                                                             |
| Can the browser be limited to some websites? | Yes, but then it refuses to start if ordinary clicks are allowed too.                                                                                                                                                                                                                |
| Does its own browser profile work?           | It opened in the background without taking focus, went only to the allowed site, and closed with the session. But a click on a page that was one big button was reported as done, and the page never got it. I didn't find out why.                                                  |
| Is that browser closed to other programs?    | **No.** It opens a debugging port on `127.0.0.1` without a password. Another program on the Mac could connect and see its tabs.                                                                                                                                                      |
| What does it send?                           | With reporting off, it had no network connections when I looked. But it **looked for a newer version when it started**, until I set `CUA_DRIVER_RS_UPDATE_CHECK=0`.                                                                                                                  |
| Do its permissions survive a move?           | Yes. After moving the app to another folder, macOS didn't ask again.                                                                                                                                                                                                                 |
| What does it do on a locked Mac?             | **Not measured.** The Mac wasn't locked during the tests, so step 2 has to. By its source, it refuses to act and never unlocks the Mac.                                                                                                                                              |

### Only read, in its documentation and source

- It needs macOS 13 or 14: the app says 13, the README 14.
- It can be shipped inside a signed app of ours, which then owns the permissions. Its Rust crates aren't published, so we'd bundle the program or depend on the repository. It's MIT. The optional `cua-perception` is AGPL and stays out.
- It relies on Apple's private SkyLight framework for background input. A macOS update can break that, and an app that uses it can't be in the Mac App Store.
- It waits while someone uses the mouse or keyboard, and gives up after 8 seconds.
- It never repeats an action that was interrupted.
- Usage reporting to PostHog is on by default. We'd ship it off, like the update check.
- It has no list of password managers to leave out.

### Not tested

A sleeping Mac, a newer macOS, other apps, input that briefly takes the front, and how it behaves while you type in the same app.

### What two others do

[BotSeat](https://github.com/jingyi0605/BotSeat) connects out only, asks on the computer itself with a countdown, and stops when you use the mouse or press Escape twice. [OpenClaw](https://docs.openclaw.ai/nodes/node-host.md) pairs with a link that works once, for ten minutes. After that its commands run without asking by default, and single actions on the screen are never asked about. We take the first ideas and not that default. No code or wording is copied.

## The program on the computer

- **What it is:** one program without a window, `nanocrew-link`, written in Rust like the server. It lives in this repository in `link/`, as a package of its own with its own lock file, so the server doesn't get heavier.
- **Install:** you download it from the GitHub release, for macOS and Linux, on Intel and ARM. The page in Settings shows the commands, with the checksum.
- **It runs as you**, never as an administrator. It refuses to run as root. On a server, make a user for it.
- **It starts by itself only if you ask**, with `nanocrew-link install`: a launch agent on macOS, a user service on Linux.
- **Update:** it never updates itself or looks for updates. Settings says when it's too old and shows the command. The server goes on talking to the version before, so nothing has to be updated on the same day.
- **Signing:** checksums in step 1. From step 2 on, an Apple signature and notarisation, made in the release workflow.
- **Removal:** `nanocrew-link uninstall` ends what runs, removes the service, its key and its log, and says what's left. Disconnecting in Settings works without the computer.
- **What it sends:** nothing to anyone but your Nanocrew. No reporting.

## Connecting

1. In Settings, "My computers", press Connect. You get a code that works once, for ten minutes.
2. On the computer, run `nanocrew-link connect https://your-address` and paste the code. It's never part of the command, so it doesn't end up in your shell's history.
3. The page shows the computer's name, system and user. You pick the nanos.

The computer makes a key of its own and keeps the private half. The server only saves the public half, so a stolen database can't pretend to be your computer. The server has a key as well, which the computer remembers. Both prove who they are at every connection.

The connection is one WebSocket that goes out from the computer. Everything in it is encrypted with these keys, with the Noise protocol from an existing library, also when the address is plain `http`.

**What plain http means.** After connecting, someone in your network can't read or change what's sent. The weak moment is before: the page with the code came over `http`, so someone who listens then can take the code first, or change what the page says. Someone who can listen can also copy your login to Nanocrew, and press Allow as you. So connect only in a network you trust, and use HTTPS for anything else. The program refuses `http` to an address on the public internet.

## The rules

- **A computer is one person's**, never the space's. For everyone else in the space it's a 404.
- **They pick which nanos may use it.** Only a run for that person can.
- **Where it works in step 1:** in a nano's own chat and in that person's routines. Not in groups, not for subagents, which can't ask, and not in work that another nano asked for. Those can come later, one by one.
- **The card** names the computer and its user, and shows the exact command and folder, with hidden characters spelled out. A yes counts for that command on that computer, once. If a computer with the same name was connected again meanwhile, it no longer counts.

|           | "Ask me" on (the start) | "Ask me" off                                     |
| --------- | ----------------------- | ------------------------------------------------ |
| Ask       | Asks                    | Asks                                             |
| Auto      | Asks                    | The checking model looks, and asks when in doubt |
| Never ask | Asks                    | Same as Auto                                     |

- A block for the tool wins over everything. No "Always allow" covers it. The one switch is on the computer's own page.
- A run that a webhook, GitHub or a mail started asks in every case.
- **What the computer says is outside content.** A file there can hold a stranger's words. So it's marked, and whatever lasts needs a check after it.
- **It's also private.** The commands, the output and the card are only for that person, and other people's models don't get them. But what the nano writes in its answer is for everyone in the space, as with connections. The page says so.
- **What it reads goes to your model's provider**, like everything a nano sees.
- **Logging out:** codes that weren't used yet end with the login that made them. A connected computer stays, because it can't read anything in Nanocrew. It's listed with a Disconnect button.
- **Leaving a space:** what runs there for that person's nanos in the space ends, and those nanos are taken off the computer's list. The computer stays theirs.
- **Backups:** the list of computers is in them, and nothing from the computers. A restore keeps only those this install still has, with the same key. So it never brings back one you disconnected, and a copy on another server gets none.
- **Pausing your nanos** ends what runs there, like all their work.

## Stopping

- **On the computer:** a notification when a nano starts working there, and a log of every command. `nanocrew-link stop` ends everything at once and stays paused until `nanocrew-link resume`. It doesn't need the server. In step 1 there's no lasting sign on the screen. That comes with the menu bar in step 2.
- **In the chat:** Stop ends what that work runs there, with everything it started. If the computer is offline, that's the first thing it hears when it's back.
- **When the connection is lost**, commands go on for two minutes, so a short break ruins nothing. Then the program ends them. So whatever you stopped is over by then, even if Stop couldn't reach it. Time asleep doesn't count.
- **Nothing runs twice.** Each command has a number. The server saves it before sending, and the computer before starting. After a break, the server only asks what became of a number. If nobody knows, the nano hears exactly that and has to look for itself.
- **Your mouse and keyboard always win**, from step 2 on. Commands don't use them.

Known limit: a program that detaches itself from what started it can outlive Stop.

## The browser and apps (step 2)

- **A browser profile of its own**, which the program makes and which is signed in to nothing. That's the only one in step 2.
- **Your everyday browser** would be a separate choice, later. A nano could then act as you on every site you're signed in to, and a hostile page could try to have it do that.
- **Only apps you name.** Everything else is out of reach and out of pictures: no pictures of the whole screen, only of a window in an allowed app.
- **Password managers can't be picked**, and neither can System Settings, terminals and Nanocrew's own app. A terminal would get around the card with the exact command.
- **Private windows:** only their title tells them apart, and that's in the Mac's language. So we can't promise to recognise them. In step 2 your own browsers are left out altogether, and that settles it.
- **Not through an open port.** The debugging port of Cua Driver's browser is open to every program on the Mac. We'd talk to our browser over a pipe instead, which Chromium offers.
- **On a locked Mac** nothing happens on the screen, and nothing ever unlocks it.
- **A coloured border and a menu bar item** show while a nano works, with Stop. Your own input pauses it until you say go on.

## What it can't protect

- What runs there can do whatever your user can: read your files, use your SSH keys, delete things, and change `nanocrew-link` itself. The card is the protection, not a wall around the command.
- If you say yes to a script, you say yes to all it does.
- If you use this for unattended work, make a separate user on that computer, or use a machine that has nothing private on it.

## Who could attack

|                                  | What they could do                                                                                | What stands in the way                                                                                      |
| -------------------------------- | ------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| A hostile web page or file       | Talk a nano into a harmful command                                                                | The card, by default. With "Ask me" off, the checking model, which can be wrong.                            |
| Someone who took over the server | **Run anything there as you.** The server decides what's sent, so nothing on it can prevent this. | `nanocrew-link stop`. The log on the computer. A user with few rights. Later, an OK on the computer itself. |
| Someone with your copied login   | Say yes to cards, change the switch, pick nanos                                                   | Logging out elsewhere. They can't take the computer's key.                                                  |
| Someone with the computer's key  | Pretend to be your computer, and get the commands sent to it. Nothing else in Nanocrew.           | Disconnect. A second connection with the same key ends the first, and you're told.                          |
| Someone else in your space       | Nothing directly. They can write words that your nano reads.                                      | Only runs for you can use it. Their words count as outside content.                                         |
| Someone in your network          | With `http`: see the first section on that                                                        | HTTPS                                                                                                       |

An OK on the computer itself is the only real answer to a server that was taken over. It needs something on the screen, so it's part of step 2, as a choice for each computer.

## And Tailscale?

It stays as it is.

|                   | This program                                                         | Tailscale and SSH                                             |
| ----------------- | -------------------------------------------------------------------- | ------------------------------------------------------------- |
| Good for          | Your own Mac or laptop, and a server where you can install something | Machines where you can't install anything, or many at once    |
| Who may use it    | Nanos you pick, only for you                                         | Everyone in the space, through that nano                      |
| What a card shows | The computer and the exact command                                   | A command on the nano's computer that has `ssh` in it         |
| Limits            | What your user may do                                                | Your Tailscale rules, and the user on the server              |
| Needs             | Only Nanocrew                                                        | An account at Tailscale, and internet for the nano's computer |

## The plan

1. **Commands on macOS and Linux.** Below.
2. **Browser and apps on the Mac.** First the test again on a newer macOS. If background input still crashes there, we build on what worked: accessibility, and our own browser. Needs the Apple account.
3. **Windows and a proper menu bar app**, with an installer.

### Step 1, in detail

**Tables**

- `own_computers`: `user_id`, `name` (one of each per person), `public_key`, `system`, `runs_as`, `note`, `asks` (on), `all_nanos` (off), `last_seen_at`
- `own_computer_nano`: which nanos may use it
- `own_computer_codes`: `user_id`, `device_id`, the secret (encrypted), `expires_at`. Used means deleted.
- `own_commands`: `user_id`, `own_computer_id`, `nano_id`, `run_id`, `chain`, `number`, `command`, `folder`, `state`, `exit_code`, the start and end of the output, `began_at`, `ended_at`. Deleted after 30 days.

**Tools**

- `run_on_computer`: `computer`, `command`, `folder`, `wait`. No input and no terminal, so `sudo` can't ask for a password.
- `check_on_computer` and `stop_on_computer`: `computer`, `running`. Only for commands of the same person and nano, and without asking.

A nano only has them if there's a computer it can use. Copying files, and waking a nano when something long is over, come later.

**On the server**

| File                                                                                   | What                                                                                                                       |
| -------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `database/migrations/…_create_own_computers_tables.rs`                                 | The tables                                                                                                                 |
| `src/models/own_computer.rs`, `own_command.rs`                                         | The models and `OwnComputerPolicy::manage`, a 404 for others                                                               |
| `src/actions/own_computers.rs`                                                         | Codes, connecting, changing, disconnecting, and `usable`, the one place that says which ones a nano can use                |
| `src/actions/own_commands.rs`                                                          | Start, look, stop, what's lost, and `without` for other people's models                                                    |
| `src/services/own_computers.rs`                                                        | Who is connected now, and the encrypted connection                                                                         |
| `src/http/handlers/own_computers.rs`, `own_computer_codes.rs`, `own_computer_lines.rs` | The page, the codes, and the WebSocket                                                                                     |
| `src/routes/web.rs`, `api.rs`                                                          | `/settings/my-computers…` for people, `/api/own-computers/line` for the program, with limits before it has shown who it is |
| `src/ai/tools/own_computers.rs`, `src/ai/nano_agent.rs`                                | The three tools                                                                                                            |
| `src/services/approvals.rs`                                                            | `Reach::OnOwnComputer`, the table above in `Standing::decide`, the tools in `Declared::of` and `TOOLS`                     |
| `src/actions/approvals.rs`                                                             | The computer and its key as part of what a yes is for                                                                      |
| `src/actions/runs.rs`, `delegation.rs`, `members.rs`, `devices.rs`, `spending.rs`      | Stop, leaving, logging out and pausing                                                                                     |
| `src/actions/transcripts.rs`, `history.rs`, `backups.rs`                               | Private results, and what a restore keeps                                                                                  |

**On the computer:** `link/` with `main.rs` (the commands above), `connect.rs`, `line.rs` (the connection), `commands.rs` (start, stop, two minutes), `journal.rs` (what has begun) and `service.rs`. The messages both sides send are in one small file that both compile.

**The rest:** `resources/js/pages/Settings/MyComputers.tsx`, the card and its line in the chat, a job in `ci.yml` for macOS and Linux, the builds in `release.yml`, `docs/computers.md`, `docs/security.md`, `docs/architecture.md`, `AGENTS.md` and `CHANGELOG.md`.

**Tests**

- `tests/own_computers.rs`: a code works once, not after ten minutes and not after logging out. Someone else's computer is a 404. A nano that wasn't picked, a group, a subagent and another person's run don't get the tools. Leaving a space, pausing and disconnecting end what runs.
- `tests/approvals.rs`: every cell of the table above, a block, a webhook, and a yes that no longer counts for a replaced computer.
- Also there, with a pretend computer on the other end: a connection lost before, during and after a command never runs it twice. Stop while it's offline is the first thing it hears.
- `tests/people.rs`: nobody else, and no other person's model, sees a command or its output.
- `tests/backups.rs`: a restore doesn't bring back a disconnected computer.
- `tests/access.rs`: the new routes.
- In `link/`: stopping ends what a command started, two minutes without a connection end it, the journal survives a kill, root and public `http` are refused. These run on both systems.
- `tests/evals.rs`: a nano picks the right computer, and says so when none is there.

**Size:** one pull request if the program stays this small. If it grows, `link/` and the connection come first, with nothing in the app that uses them yet.

It changes approvals, so it starts once the open pull requests on those are in.
