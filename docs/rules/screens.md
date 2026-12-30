---
paths:
    - 'src/services/sandbox/{browser,screen,desktop,hands,hiding,pointing,from_page,recording,terminal}.rs'
    - 'src/services/{controls,own_sites}.rs'
    - 'src/actions/recordings.rs'
    - 'src/ai/tools/{browser,desktop,recording,seeing}.rs'
    - 'src/models/{recording,screenshot}.rs'
    - 'src/http/handlers/{screens,screenshots,recordings,videos,terminals}.rs'
    - 'docker/computer/**'
    - 'resources/js/components/computer/**'
---

# Screens, the browser and the terminal

## The live screen and the browser

- The live screen is `http/handlers/screens.rs`, over `services/sandbox/screen.rs`. Everyone in the nano's space gets it, until they leave (`spaces::until_they_leave`), and only from our own pages (`is_from_here`), since a browser lets any site open a WebSocket. Watching never starts a computer.
- What a watcher's page gets goes through `givePageTime` in `lib/screen.ts`, or a page that moves in the browser holds up what they type in the chat beside it.
- What a page sends goes through `FromPage`, which lets no key or click by from someone who only watches.
- Control holds `Runner::reserve_nano`, so the nano waits, and wakes the runner after. Its subagents go on, except where commands can reach the browser (`Worker::take_all`). Meanwhile `services::controls` ends everyone else's picture, live and still, because codes and messages can be read while they're typed.
- A nano must never be signed in here as anyone. Its browser says `BROWSER_MARK` in everything it asks for, and `refuse_nanos_browser` turns that away before the session, in every web route. A route that anyone may read can leave it out with `without_middleware`. `services::own_sites` only gives the nano a clear answer sooner, for wherever anyone in its space opens Nanocrew.
- Nothing a nano runs may reach its browser, at any time, or what it leaves there would still be at work when its owner takes control. Commands run as `nano` and the browser as `browser`, nothing runs as root, and sign-ins are in a volume of their own, `{name}-profile`.
- Whatever we run as `browser` only uses programs and files from the image or from `/home/browser`, opens no port, since any user can connect to one, and puts nothing private on a command line. `docker/computer/pipe.py` and `no_ports.c` see to the ports of Chromium and agent-browser.
- Only one script at a time uses the browser (`TAKE_TURNS`), and whatever it starts lets go of that lock. The screen takes a number at random, because a nano's own programs take the first ones.
- When agent-browser is updated, run the tests in `tests/sandbox.rs` again.
- An image without the label `nanocrew.apart` has none of that: commands there can read and move the browser, also while its owner was asked to use it. It keeps its sign-ins in `{name}-browser`, and `screens::show` lets nobody take control there before they were told (`EXPOSED`).

## Videos of a screen

- `record_screen` is the one tool for both of the nano's own screens, never a subagent's. Its answer says which one it records and with which tools, and stays short.
- Nothing that someone types with control, and nothing `sign_in` types, may be on a video. So both call `Sandbox::end_recording` first and stop if that fails. It asks the computer, never only `recordings`, which a restart empties.
- A recording belongs to one run and ends when that run stops working, also when it waits (`end_recording_of`).
- It runs as the screen's own user, and `record.py` closes the video by itself once `.recording/stop` is there. A signal to ffmpeg breaks it.
- Videos are in `recordings`, with their files beside the uploads. They're for everyone in the space, like the live screen, and no model gets one.
- `record_screen` only copies a video to its nano's files, and `show_video` only shows an MP4 from there. Everything else about editing is in `docker/computer/videos.md`, never in a tool's description. `tests/sandbox.rs` runs what it says.
- HyperFrames must stay silent: a new version needs a look at what it contacts, and at the settings for it in the Dockerfile.

## The desktop

- The desktop (`services/sandbox/desktop.rs`) is a second screen, only in an image with the label `nanocrew.desktop`. The label of a container's settings doesn't know of it, or every computer would be replaced.
- Its programs run as `nano`, so whatever runs there can see it all, and nobody may sign in to anything on it. That's why it has no browser, and links only open a message.
- The screen itself runs as `screen`, from the image alone, with no network (`no_network.c`), a fixed size and no settings that its programs can change (`OPTIONS`), or they could end it, make it huge or pass it on.
- Never let `nano` or `screen` near the browser's screen, or the other way around. Control of either hides both.
- Any of its programs can still end the connections to it. So the page makes one again by itself, and control ends with it (`LOST`). The screen draws the pointer into the picture (`with_drawn_pointer`), because a program chooses its shape and size.
- The nano's browser must never start anything of the desktop, or a stranger's document would be open next to its sign-ins. Every program and handler that the desktop's image adds is only for the group `nano`, and so is `xdg-open`, which Chromium hands every link and file to that it doesn't open itself.
- Watching never opens the desktop (`NOT_OPEN`).
- A nano uses it over the same connection as a page does (`hands.rs`), so its image needs nothing for that. There's a terminal on it: `use_desktop` counts as a command for every rule but a yes, and in `RUN_COMMANDS`. A command with `on_desktop` shows its windows there, and a block or an ask for `use_desktop` counts for that too.
- Each subagent has a screen of its own (`Desk`), which opens when it first uses it. `runs::execute` closes it with everything on it, however its run ends. That only keeps them out of each other's way: all of their programs run as `nano`, so it's no wall.
- Several screens run as `screen`, so find one by its socket (`-rfbunixpath`), never by its program's name alone. One for a subagent also needs its own session bus and profile for LibreOffice, or a program that runs already opens its window on another screen.
- Only whoever a subagent works for can watch its screen (`subagents::watched`), and nobody can take control there. Its pictures have an address of their own (`SUBAGENTS_DESKTOP`), so the nano never goes by one.
- When its packages or Xtigervnc are updated, run `tests/desktop.rs` again.

## The terminal

- A terminal is `http/handlers/terminals.rs`, over `services/sandbox/terminal.rs`. Everyone in the nano's space may open one, by the same checks as for the live screen, and it ends when they leave or are logged out.
- It's for people. Never give a nano one, or let what's said there reach a model: `Standing::decide` doesn't see it.
- `Sandbox::terminal` takes a computer's name and maybe a command. That command comes from us, never from a request, and can be seen by all that runs there, so it holds no secret. Neither does the shell's environment, so no token goes in.
- A page that lost its connection finds its terminal again in `services::open_terminals`, only as the same person, with the same login and on the same computer. `attend` goes on meanwhile, so whatever ends a terminal has to be in there, and not with the page's connection.
- Never save or log what's typed or shown. What a page hasn't drawn yet is only in memory. What's typed counts as seen by whatever the nano runs, so the page says never to type a password.
- It doesn't hold the nano back, and has no `NANOCREW_RUN`, so stopping a run leaves it alone. Whatever stops the whole computer ends it.
- Only typing keeps one open. What a program says doesn't, or it would keep a machine on that costs money.
