# Nanocrew

Self-hosted AI teammates, written in Rust. Each one is a **nano**: it has a job, a memory, and its own computer.

Nanocrew is built with [Laravel for Rust](https://github.com/laravel/rust). It's early, so expect rough edges.

## What works

- Create nanos and chat with them, with replies streaming in live
- Each nano runs commands in its own Docker container, and its files persist
- See what's on a nano's computer: browse, preview, upload, download and delete its files, or stop and reset it
- Nanos search the web right away and without a key, and read the pages they find, also [without internet access](docs/server.md#nanos-with-internet-access) for their computer. You can point them at [your own SearXNG](docs/server.md#your-own-web-search), use [Firecrawl](https://www.firecrawl.dev) or [Treg](https://treg.to), or turn search off
- They can also use a browser in their own container, once you [turn that on](#give-nanos-a-browser)
- Nanos ask before they run a command, change a file or use the web. You can let a model check instead, turn asking off, and always allow, always ask about or block a tool or a site
- Once a nano has read something from outside, such as a web page or a file, what it saves to memory, and the routines and skills it writes, are checked first
- Nanos remember facts between chats, on their own or shared by the whole crew, and you can edit what they remember
- Put up to ten nanos in a group chat, and mention the ones you want an answer from
- Nanos ask each other for help, and split off short-lived helpers for work that can go side by side
- Archive a nano you don't need now, and restore it later with everything it had
- A nano keeps working if you close the tab, and picks up again if the server restarts
- Send more messages while it works and it reads them at its next step, or stop it. You can go on chatting while it waits for your OK
- Reply to an earlier message, yours or a nano's
- See what a nano did in one line, and open it for every step
- Give a nano routines: work it does on schedules, up to five each, [when another app calls a webhook, or when something happens on GitHub](#start-routines-from-other-apps). Set them up yourself or ask in the chat
- Nanos make pages: reports, dashboards and status boards that they keep up to date, also from a routine. Go back to an older version, print one, or share it with a link that you can turn off
- Ask for an expense tracker, a small CRM or a trip planner, and a nano makes a page you work in: add, change and search records, move cards on a board, and see totals that keep up. Everyone in the space sees a change at once, what was deleted can come back for 30 days, and lists go out and in as CSV files
- Write skills: steps for a kind of task, with files if you like. Nanos load one when it fits, or you pick one with `/`. Start with one of the five that come along, ask a nano to save what it just did, or add one from a public GitHub repository after reading all of it
- Send files. They go into the nano's workspace, and the model sees images
- Connect Anthropic, OpenAI, OpenRouter, Gemini, xAI or an OpenAI-compatible server such as Ollama, and pick a model for each nano
- Connect other services, such as Google Calendar, Slack, GitHub and Notion: pick one from a list, search the public list of MCP servers, or enter an address. An API with an OpenAPI description works too. Choose which nanos may use them, and when they ask you first
- Or sign in with ChatGPT and let your nanos use your Go, Plus, Pro or Business plan
- Write to your nanos from [Telegram](#telegram), with files, and answer what they ask there
- Get notified in your browser or in Telegram when a nano needs you, finishes something long, or a routine reports. Each nano has its own setting
- See which models your nanos used, how many tokens, and about what it cost, and what's left on an OpenRouter key
- Log in with a [passkey](docs/server.md#passkeys): your fingerprint, face, PIN or security key. See where you're logged in, log out everywhere else, and change your password
- Share a space with others: invite them with a link, and work with the same nanos, groups, chats and memory while everyone keeps their own keys, connected services, skills and approvals

## Install it

You need [Docker](https://docs.docker.com/get-started/get-docker/), and an API key for a model provider, a ChatGPT plan, or a server such as [Ollama](https://ollama.com). `docker compose version` has to say 2.24 or newer. On Windows, run the commands in [WSL](https://docs.docker.com/desktop/features/wsl/), not in PowerShell.

There's no release to download yet, so for now you build it from source. That needs 4 GB of free memory and 10 GB of disk space, and takes about 10 minutes on four cores.

```sh
git clone https://github.com/timborovkov/nanocrew && cd nanocrew
printf 'COMPOSE_FILE=compose.yaml:compose.build.yaml\nCOMPOSE_PATH_SEPARATOR=:\n' >> .env
chmod 600 .env
docker compose up --build --detach --wait
```

The lines in `.env` make every `docker compose` command use your own build.

Once there's a release, this is all it takes. Until then, it fails because there's nothing to download:

```sh
mkdir nanocrew && cd nanocrew
curl -fsSLO https://raw.githubusercontent.com/timborovkov/nanocrew/main/compose.yaml
docker compose up --detach --wait
```

Open <http://localhost:8000> and sign up. The first account owns the install, and sign-up closes after that. Then connect a model in Settings, under Models. Ollama on the same machine is at `http://host.docker.internal:11434/v1`, once it [listens on more than localhost](https://docs.ollama.com/faq).

Nanocrew controls Docker on your machine, to give each nano a container. **That amounts to root on the machine**, so run it only where that's fine.

- [Run it on a server](docs/server.md), with HTTPS and a firewall for nanos
- [Run it on Railway](#run-it-on-railway)
- [Back up and restore](docs/backups.md)
- [Update it](docs/updates.md)
- [Run it from source](#develop)

Settings go in a file called `.env` beside `compose.yaml`. It can hold secrets, so run `chmod 600 .env` once, and only you can read it. After you change it, run `docker compose up --detach --wait` again. If something else uses port 8000, set `NANOCREW_PORT` to another one there.

Install it once per machine. A second folder with the same `compose.yaml` controls the same Nanocrew, not another one.

To use a ChatGPT plan, choose ChatGPT plan under Add provider and sign in. This uses OpenAI's [sign-in for open-source apps](https://developers.openai.com/siwc/token-sharing-open-source), which is a preview. OpenAI only sends you back to `127.0.0.1`, so if Nanocrew runs on another machine, your browser ends up at a page that can't load. Copy that page's address into Nanocrew to finish. A paid or hosted service built on Nanocrew needs OpenAI's approval first.

### Share it with others

Everyone has a space of their own, with its nanos, groups, chats and memory. In Settings, under Space, an owner can invite people with a link. A link lets one person in, for seven days, and they can make an account with it while sign-up is closed.

Everyone in a space can use its nanos and see their chats, files and what their browsers are signed in to. What someone writes goes to the AI provider of whoever the nano works for next. A nano works with the key, connected services and rules of the person who wrote to it, and only they can answer what it asks. Memory is per space: what a nano saves for one person, the others' work there sees too, marked as someone else's.

Set up [email](https://laravel.com/rust/docs/mail) with `MAIL_MAILER` to send invites from Nanocrew too.

### What it costs

Settings, under Usage, counts every answer from a model. It starts with this version, so earlier work isn't there. An answer that was stopped or failed halfway may be missing or only partly counted, because the provider often doesn't say what it took.

Costs are estimates. Nanocrew gets the public price list from [models.dev](https://models.dev) at most once a day and keeps the price an answer got. A model that isn't on the list yet is tried again for two weeks. Your provider's bill is what counts. What a ChatGPT plan covers is shown apart from what you spend.

OpenRouter tells Nanocrew what's left on a key. The other providers don't tell a normal API key, and OpenAI doesn't let other apps see what's left of a ChatGPT plan, so for those you see what your nanos used.

### Give nanos more tools

The standard image is plain Debian, and a nano without internet access can't install anything. Build the one that comes with a web browser, Python, Node.js, Git, and libraries for Excel, Word, PowerPoint and PDF files, and charts:

```sh
docker build --tag nanocrew-computer docker/computer
```

This needs a copy of this repository. Then set `SANDBOX_IMAGE=nanocrew-computer` in `.env` and restart. Rebuild it now and then with `--pull --no-cache` added, to get security updates. Nanos move to the new image the next time they use their computer.

### Telegram

Whoever has the first account sets it up in Settings, under Messaging, with a token from Telegram's @BotFather. Everyone on the install then links their own Telegram account there with a code. You can't write in a group from there, but you do get its notifications and can answer its questions. In your own chats, start a message with `/` and a skill's name to use that skill, as in the app.

The server asks Telegram for messages, so it needs no public address. If it has one, and `APP_URL` starts with `https://`, Telegram can call it instead. Use a bot for one install only.

### Start routines from other apps

Open a routine from its nano's chat. Both of these can sit beside its schedules, and what they send reaches the nano marked as from outside. `APP_URL` has to be an address the other side can reach.

- **Webhook:** anything that can send a `POST` request with the header it shows you, or one signed as on [standardwebhooks.com](https://www.standardwebhooks.com). A request that comes while the routine is still busy is refused with a 409, so the sender can try again.
- **GitHub:** choose **Add GitHub**, and paste the address and secret in the repository's settings on GitHub, under Webhooks. Choose `application/json` there. It can start for pushes, issues and pull requests. GitHub doesn't send an event again by itself, so up to 10 wait while the routine is busy. Pausing or stopping the routine drops them, and so does a change after which they no longer fit. A run that already has its place in the queue keeps it. If a run failed, or never got its turn, send its event again from GitHub.

With words under **Only when an event contains**, an event starts the routine only if it holds one of them. Upper and lower case are the same. Other events are listed as skipped, without what they said, and don't use your model. Words after the first 16 KB count too, but a nano only gets to see those 16 KB.

A nano can set this up too, but it never sees an address or a key. You make the key in the routine and paste it yourself.

### Notifications

Browsers only allow these over HTTPS or on `localhost`. Turn them on in Settings, under Notifications, in each browser that should get them.

### Give nanos a browser

The standard image has no browser, and no network to browse. Build `nanocrew-computer` as above, which has one. Then set these in `.env` and restart. On a server, [set up the firewall first](docs/server.md#nanos-with-internet-access) and use its network instead of `bridge`.

```sh
SANDBOX_IMAGE=nanocrew-computer
SANDBOX_NETWORK=bridge
SANDBOX_MEMORY=1g
```

While the browser is open, you can watch it live in a nano's Computer panel. Take control to use it yourself, and hand it back when you're done. The nano waits meanwhile. It can also ask you to step in, for example to sign in or to solve a CAPTCHA. Its model doesn't see your part, but it does see what's on the page afterwards.

The browser stays signed in, also after the computer slept or stopped. Resetting the computer signs it out everywhere.

Commands can't get to this browser. A script that needs one, with Playwright or `agent-browser` for example, has to start its own, which isn't signed in to anything. This needs an image of `nanocrew-computer` from this version or later. With an older one, programs on the computer can see and use the browser, also while you type, and Nanocrew tells you so before you take control. For two browsers to run at once, set `SANDBOX_PROCESSES=512`.

After you move to such an image, commands no longer run as root, `pip` and `npm` install into the nano's own home folder, and every nano's browser is signed out once. Rebuild the image to move, or on Railway [name the newer one](#run-it-on-railway). Going back to an older version of Nanocrew with the new image leaves nanos unable to change their files, so go back to the older image too, before that.

This gives every command a nano runs internet access too, not only the browser. `nanocrew-computer` replaces the old `nanocrew-browser` image, which is no longer updated.

A computer is replaced when its image or settings change, and once after upgrading to this version. Files in `/workspace` are kept, but anything a nano installed elsewhere is lost.

Memories saved before this version aren't marked as unchecked, even if a nano saved them after reading something from outside. Look through shared memory once after upgrading, because all your nanos read it.

Known limit: a page can lay an invisible frame from another site over its own button, so a click you approve on one site could land on the other.

### Give nanos a desktop

A nano's computer can have a desktop too, for you to use: its files, a terminal, a text editor, and LibreOffice for documents, tables and slides. Nanos don't use it themselves yet. Build the image that has it, which is about 0.7 GB larger than `nanocrew-computer` and has everything that one has:

```sh
docker build --target desktop --tag nanocrew-desktop docker/computer
```

Then set these in `.env` and restart:

```sh
SANDBOX_IMAGE=nanocrew-desktop
SANDBOX_MEMORY=2g
SANDBOX_PROCESSES=512
```

At a provider, use `ghcr.io/timborovkov/nanocrew-desktop`. There, the Desktop tab shows up once the computer has been started. Computers with less than 1.5 GB of memory have no desktop.

In a nano's Computer panel, choose Desktop, then Open desktop. The nano waits until you hand it back. What you left open stays open until the computer turns off, which also happens when someone stops the nano. Save your work, or it's lost then. Everyone in the space can watch while nobody has control.

**Never sign in to anything on the desktop.** Everything a nano runs can see it, and what you type there. That's also why it has no web browser. The nano's own browser stays apart: nothing on the desktop can get to it.

### Choose where computers run

Settings, under Computers, says where every nano on the install has its computer: in Docker on this machine, which is the default and costs nothing extra, or at a provider. Only the first account sees that page. Until something is chosen there, the server's configuration decides.

After a switch, nanos start with empty computers, and the old ones are stopped but kept, so you can switch back. "Bring files over" copies each workspace to the new computer, up to 5 GB each. It waits for nanos that are working, and never replaces a file: what would be in the way goes in a folder like `files-from-railway`. What was installed outside `/workspace` stays behind, and so does what the browser is signed in to. Remove the old computers on the same page when you don't need them. A provider may charge for them until then.

Another engine works if it comes with a `docker` command, like Podman with its `podman-docker` package. That was tried with Podman 4.9 as root, but not with rootless Podman.

#### E2B

[E2B](https://e2b.dev) gives each nano a virtual machine of its own, with its usual container inside, also when the server can't run Docker. Enter an API key in Settings, under Computers. Connecting makes a template called `nanocrew-docker-1` in your E2B account, which takes a few minutes the first time. It stays there when you disconnect, and you can delete it once no nano has a computer at E2B.

E2B charges while a machine is awake. It's paused after 10 idle minutes, which keeps its files but stops the programs in it, and wakes when the nano needs it. E2B also pauses a machine that has been awake for an hour on the free plan, or a day on others, even in the middle of a command.

#### Daytona

[Daytona](https://www.daytona.io) gives each nano a virtual machine of its own too. Make an API key there that may write and delete sandboxes and snapshots, and enter it in Settings, under Computers. Connecting makes a snapshot called `nanocrew-docker-1` in your Daytona account, which can take a few minutes. It stays there when you disconnect, and you can delete it once no nano has a computer at Daytona.

Each machine has 2 processors, 4 GB of memory and a 10 GB disk. It's stopped after 10 idle minutes, which keeps its files, and wakes when the nano needs it. Daytona charges for the whole machine while it's awake, and for its disk while it's stopped. The tier of your account limits how many can be awake at once. Below tier 3, machines only reach the sites on [Daytona's list](https://www.daytona.io/docs/en/network-limits), also when `SANDBOX_NETWORK` gives nanos the internet.

### Run it on Railway

[Railway](https://railway.com) services can't run Docker, so there each nano gets a [Railway Sandbox](https://docs.railway.com/sandboxes): a virtual machine of its own, with its usual container inside. The sandbox sleeps after 5 idle minutes, which costs nothing, and wakes when the nano needs it. This needs the Hobby or Pro plan, because on others Railway deletes idle sandboxes.

1. Create a service from this repository. It builds the `Dockerfile`.
2. Attach a volume at `/app/storage`. The database, uploads and the key that protects saved provider keys are there, so without it every deploy starts from nothing. Set `APP_KEY` yourself if you'd rather keep that key elsewhere.
3. Set these variables on the service:

```sh
APP_URL=https://${{RAILWAY_PUBLIC_DOMAIN}}
TRUSTED_PROXIES=*
# Something long and random that only you know. Without it, nobody can sign up.
SIGN_UP_CODE=
# Optional, for nanos with more tools and a browser.
SANDBOX_IMAGE=ghcr.io/timborovkov/nanocrew-computer
# Optional, to give nanos internet access, which the browser needs.
SANDBOX_NETWORK=bridge
SANDBOX_MEMORY=1g
```

4. In the project's settings, under Tokens, create a token for the service's environment. Add it to the service as `RAILWAY_SANDBOX_TOKEN`, or enter it in Settings, under Computers, once you've signed up. Nanos can chat without it, but have no computer.
5. Give the service a domain, and sign up with your `SIGN_UP_CODE`. The first account owns the install, and the code keeps strangers from getting there first.

[Back it up](docs/backups.md#on-railway) before you deploy a new version.

Keep it at one replica, and don't turn on app sleeping: nanos work in the background.

A nano's files only exist in its sandbox. Deleting the sandbox in Railway deletes them. Programs a nano left running stop when its sandbox sleeps.

A nano keeps the version of `SANDBOX_IMAGE` its sandbox first downloaded. For a newer one, name it by its digest, like `ghcr.io/timborovkov/nanocrew-computer@sha256:…`. Every nano moves to it the next time its computer turns on, and files in `/workspace` are kept. Resetting a computer also gets a newer image, but deletes its files.

## Security

Nanos run commands a model wrote, so treat this as software for you and people you trust.

- Containers start with no network, no Linux capabilities, and memory, CPU and process limits. `SANDBOX_NETWORK=bridge` gives them internet access. A nano can then also reach the machine it runs on, everything on its private network and, on a cloud server, the metadata address `169.254.169.254`, which can hand out the server's credentials. [Block those](docs/server.md#nanos-with-internet-access) before you turn this on somewhere that matters.
- Nanocrew searches the web and reads pages for nanos itself. The address of a page can carry something out, so without a network they only read pages while you are asked or a model checks, and on Never ask they only search. It only reads what's on the public internet, and a page goes by the same rules as one in the browser. Block both in Settings, under Approvals, for nanos that should stay off the web.
- The words of a search go to the service chosen in Settings, under Web search. The free one, Keenable, keeps them along with your server's address and may use them. A nano asks first when they look private, such as an email address, a phone number or a key, but that isn't a guarantee. It doesn't notice names, health or pay details.
- Web pages are written by strangers, and one may try to talk a nano into something. Pages reach the model marked as untrusted, but that isn't a guarantee, so think twice before letting a nano work without asking. On Never ask, what it saves to memory, and the routines and skills it writes, aren't checked either, so a page could plant something there for later chats and, through shared memory and skills, for your other nanos. Such memories are marked on the Memory page, such routines in their panel, and such skills in Settings, until you keep, edit or delete them.
- On Auto a model decides, and it can be wrong. It asks you when it isn't sure, fails or takes too long.
- Blocking a site covers the sites under it too. Nanos can't read it, and searches leave it out. Their browser can't reach it at all, not even through a redirect or a picture on another page. When you change which sites are blocked, a nano's browser restarts the next time it's used. That closes its page, and can sign it out of some sites. A command can still reach it when the container has internet access.
- A nano can use every site its browser is signed in to, with its browser tools. On Never ask, nothing asks you first. Its commands can't, because they run as another user, unless [the image is an older one](#give-nanos-a-browser). Sign in only where you'd let it work, with an account made for it if you can.
- Never sign in to Nanocrew itself in a nano's browser, because the nano could act as you. Nanocrew refuses that browser, but with [an older image](#give-nanos-a-browser) a command can interfere with it, so there that isn't a guarantee. Whatever you type on a page, its nano may be able to read.
- [The desktop](#give-nanos-a-desktop) isn't kept from what a nano runs, as its browser is. Its commands can see everything on it and what you type, so never type a password there.
- Sites can see that a nano's browser is one, and some may turn it away.
- The browser runs without Chromium's own sandbox, which needs privileges the containers never get. It runs as its own user, and the container is what holds it.
- A skill from GitHub is a stranger's text that your nanos will follow, so read it and its files before you add it. It stays at the commit you saw until you update it. Its scripts run as ordinary commands, with the same questions as any other, but on Never ask nothing stops them.
- Connected services can read what a nano sends them, and what they send back is written by others. It's marked as untrusted, like web pages. A tool that's new or that changed asks you again, whatever you allowed before. A nano that can't use a service can ask one that can. You're asked then, in every mode, unless the tool is set to Always allow. So Always allow also counts when other nanos ask through that one. What tools say about themselves is written by others too, so read it on the connection's page. Until you've looked at a tool as it is now, a nano that has it also asks before it saves to memory or writes a routine or skill on Ask, and the checking model looks at it on Auto.
- Only people can share a page, never a nano. In a shared space, that's whoever hired the nano and the space's owners. Its link shows the version you shared, until you share another one or choose to keep it up to date. Then whatever the nano saves is public at once, before you see it. Anyone who gets the link can read the page, so turn it off when you’re done. It also keeps working for someone who left the space.
- Lists on a page are only for people in its space. Someone with the link sees that there is one, and nothing of what's in it. What others in the space write in a list, and what comes from a file, reaches a nano marked as untrusted, like web pages. The fields and buttons on a page guide people: everyone in the space can open the list itself and see all of it. On Ask and Auto, a nano's request gets a check before it changes or deletes more than 50 records. You can say yes once, or for the rest of that request, for that list and that kind of change. If there's something from outside in the chat, such as a web page, a yes for the rest only covers deleting, because a changed record can't go back to what it said. The count starts anew with each message and each run of a routine. A message you send while the nano is still at work joins that work, so it doesn't start a new count, but it does end your yes, and so does a no.
- Connections only go to addresses on the internet. To let the first account use a server on your own network, set `CONNECTIONS_ON_OWN_NETWORK=true` in `.env`.
- Signing in to a service sends you back to `APP_URL`, so set that to the address you open Nanocrew at.
- What you and your nanos write in Telegram goes through Telegram's servers, where it isn't end-to-end encrypted. Whoever can open your Telegram can write to your nanos and answer their questions, so lock it and unlink it if you lose a device. What you forward there counts as a stranger's words. Files you send yourself count as yours, so say so or forward them if they aren't.
- Notifications in a browser go through its maker's push service, encrypted so only your browser can read them.
- On Railway, the project token can change everything in its environment, so give Nanocrew a project of its own. Nanos never get the token, and their sandboxes are kept off the project's private network.
- Containers share your machine's kernel. They aren't as strong a boundary as a virtual machine.
- Changing your password, adding or removing a passkey and logging out everywhere else ask for your password or a passkey again. If a passkey seems to have a copy, that login is refused and the list warns you. If you lose a device, log out everywhere else, which also ends its notifications, and remove its passkey, both in Settings, under Login.
- Saved API keys and sign-ins are encrypted with `APP_KEY`. If you change it, everyone has to enter theirs again and turn on notifications again, and the owner has to enter the key for the place computers run. A [backup](docs/backups.md) holds that key and everything else, so guard it like a password.
- A ChatGPT sign-in is saved the same way, and only ever used for its owner's nanos. Remove it in Settings, under Models, or disconnect Nanocrew in ChatGPT's settings.
- Only the first account can connect a model server on Nanocrew's own network, such as Ollama on localhost. Others need a public `https://` address.
- Nanocrew controls Docker, which is effectively root on the machine it runs on. Don't expose it to the internet without HTTPS in front.

## Develop

You need [Rust](https://rustup.rs), [Bun 1.5](https://bun.com) and Docker.

```sh
git clone https://github.com/timborovkov/nanocrew && cd nanocrew
bun install && bun run build
cp .env.example .env
cargo run -- key:generate
cargo run -- migrate
cargo run -- serve
```

Open <http://localhost:8000>. For a default model, put a key in `.env` as `ANTHROPIC_API_KEY`, or change `AI_PROVIDER`. Only the first account can use it, unless you set `SHARE_SERVER_MODEL=true`. The [AI docs](https://laravel.com/rust/docs/ai) list the options.

To work on it:

```sh
bun run hooks   # install the git hooks, once
bun run dev
```

| Check                              | Command                                                                                                      |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| Rust format and lint               | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`                                             |
| Rust tests                         | `cargo test`, or `cargo test -- --include-ignored` to include real containers, with the computer image built |
| Everything in the frontend         | `bun run verify`                                                                                             |
| Dependency licences and advisories | `cargo deny check`, `bun audit`                                                                              |

The frontend checks include [React Doctor](https://react.doctor), which has to report nothing at all. CI runs all of these, and `main` only takes pull requests that pass.

## License

[Apache 2.0](LICENSE). Code from other projects is listed in [NOTICE](NOTICE).
