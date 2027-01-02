# Update Nanocrew

[Releases](https://github.com/timborovkov/nanocrew/releases) says what's new. Make a backup, download the new version and start it, in the folder with your `compose.yaml`:

```sh
docker compose exec nanocrew nanocrew backup &&
    curl --fail --location --remote-name https://github.com/timborovkov/nanocrew/releases/latest/download/compose.yaml &&
    docker compose pull &&
    docker compose up --detach --wait
```

The second line replaces `compose.yaml`. If you changed that file, make the same changes again, or keep them in a `compose.override.yaml` beside it, which Docker Compose reads too.

To stay on one version, set `NANOCREW_VERSION=0.3.3` in `.env`. Change it there when you want another one.

The new version updates the database when it starts. The page is away for a few moments. Nanos get 20 seconds to finish what they're doing, and what they don't finish goes on after the update.

The last command waits until Nanocrew works, and fails if it doesn't.

## If it fails

`docker compose logs nanocrew` says why. To go back, you need the version you had and the backup you just made. The backup's name has both, like `nanocrew-0.2.0-20270101-080000.tar`.

1. Stop it: `docker compose stop nanocrew`
2. Set `NANOCREW_VERSION` in `.env` to the version you had. Once there's a fix, take that line out and update again.
3. Put the backup back, and start:

    ```sh
    docker compose run --rm nanocrew nanocrew restore --replace storage/backups/nanocrew-0.2.0-20270101-080000.tar
    docker compose up --detach --wait
    ```

Whatever happened after the backup is lost.

Never start an older version without restoring its backup. The database may already be changed in ways it doesn't know, and it won't notice.

`docker compose exec nanocrew ls storage/backups` only works while Nanocrew runs. Otherwise use `docker compose run --rm nanocrew ls storage/backups`.

## If you build it yourself

The first command prints the commit you have now, so keep that in case you need to go back:

```sh
git rev-parse HEAD
docker compose exec nanocrew nanocrew backup &&
    git pull &&
    docker compose up --build --detach --wait
```

To go back, run `git checkout` with that commit and `docker compose build` in place of step 2 above. Once there's a fix, make a backup, and run `git checkout main && git pull && docker compose up --build --detach --wait`.

To move from your own build to releases, take `COMPOSE_FILE` and `COMPOSE_PATH_SEPARATOR` out of `.env`, and update as above. Only do that when the latest release is newer than the last time you ran `git pull`. An older one doesn't know what your database already has.

## From 0.3.3 to the next version

### The first start takes longer

Nanocrew makes an index of all messages, for the new [search in all chats](using.md#find-what-was-said). That takes about ten seconds for 50,000 messages, and the page is away until it's done. The database grows by a bit more than half of what the text of the messages takes.

### Sort mail in Gmail

Nanos can now [sort mail in Gmail](connections.md#files-from-your-apps), which needs a permission that earlier sign-ins don't have. It lets the connection change mail and move it to the trash. Until you do this, the rest of Gmail works as before:

1. If several people sign in with your Google app, whoever registered it adds the scope `https://www.googleapis.com/auth/gmail.modify` at Google, under [Data Access](https://console.cloud.google.com/auth/scopes). A _personal_ app doesn't need that.
2. Everyone who connected Gmail signs in to it again in Settings, under Apps.

### Buttons for questions in Slack

[Questions with options](slack.md#when-a-nano-asks-you-something) can have buttons in Slack. If you set up Slack before, do this once. Until then they stay text, and you answer with a number.

1. In the [app's settings](https://api.slack.com/apps), turn on **Interactivity** under Interactivity & Shortcuts, and save. It asks for no address, because the app uses Socket Mode. You don't have to install it again.
2. In Nanocrew, open Settings, then Messaging, then the Slack app, and turn on **Buttons for questions**.

If nothing comes of pressing a button, or Slack shows a warning beside it, check the first step. Your number or your own words still work.

### More events from GitHub

Routines can also start [when a workflow is finished, and for reviews and comments](routines.md#github) on GitHub. If you added a webhook on GitHub before, it doesn't send those yet. Open it in the repository's settings there, under Webhooks. Choose "Let me select individual events" and tick the ones you want: **Workflow runs**, **Pull request reviews**, **Pull request review comments** and **Issue comments**. Then tick the same in the routine, under GitHub. Until you do both, everything works as before.

### Pinned artifacts

A pin on an artifact used to be for everyone in the space, and put it first in the Artifacts panel. Now each person has [their own](using.md#use-an-artifact-like-an-app), and it's in the list of chats. What was pinned before stays pinned for whoever hired the nano that made it. Everyone else pins it again if they want it.

## From 0.3.1 to 0.3.2

Your nanos can now answer in [Telegram groups](telegram.md#in-a-group), [Slack channels](slack.md#in-a-channel), [Teams channels and group chats](teams.md#in-a-channel-or-group-chat) and [Lark groups](lark.md#in-a-group). Files they give you arrive in Telegram, Slack, WhatsApp and Lark too. Telegram and WhatsApp need nothing for that. If you set up one of the others before, do this once. Until then it works as before, in your own chat only and with links to files:

- **Slack.** In the [app's settings](https://api.slack.com/apps), add the scopes `app_mentions:read` and `files:write` under OAuth & Permissions and the bot event `app_mention` under Event Subscriptions. Then install the app to your workspace again. If the bot's token changed, paste the new one in Settings, under Messaging.
- **Teams.** Download the Teams app from Settings, under Messaging, and upload it in place of the old one.
- **Lark.** Import the permissions from Settings, under Messaging, again. Then create a new version and publish it.

If a bot is in a group already, it starts to answer people who linked their account when they mention it.

## From 0.2.0 to 0.3.0

Nothing needs a setting before you update. If you have 0.1.0, read [the part below](#from-010-to-020) too.

These change by themselves:

- **Pull requests.** [Coding agents](coding.md), and nanos that change code themselves, now push a new branch and open a pull request when they're done. Before, they only did if you asked. If you don't want one, say so. Nanocrew looks at GitHub how it stands, with the token you connected, and shows that in the chat.
- **A key for each chat.** Some model providers now get [a random-looking text](../CHANGELOG.md#030) with each request, so they can find what they still have of a chat. It says nothing about you.
- **Enter on a phone or tablet** starts a new line. The button sends.

The rest is off until you turn it on: [your own computers](computers.md#your-own-computer), [payment cards](keychain.md#let-a-nano-pay), [pictures](models.md#pictures), [models for certain tasks](models.md#models-for-certain-tasks) and [tidying memories at night](using.md#memory-and-skills). Payment cards never go into a backup, so enter them again after you restore one.

## From 0.1.0 to 0.2.0

These two can need a setting before you update:

- **One image for their computers.** `nanocrew-computer`, the one without a desktop, is gone. A nano that needs a new computer can't get one with it. If `SANDBOX_IMAGE` in `.env` names it, take that line out. Nanos then move to [the image with everything](computers.md#whats-installed), which is about 1.2 GB to download, and keep their files and tools. If you never set `SANDBOX_IMAGE`, nothing changes.
- **Memory of their computers.** Without `SANDBOX_MEMORY`, each may now use up to 4 GB instead of 2 GB. Files stay, but programs a nano left running stop once. On a server with 4 GB or less, set `SANDBOX_MEMORY=2g` before you update.

These change by themselves:

- **Usage report.** Nanocrew now sends [a small report](telemetry.md) once a day, with counts and no names, content or addresses. Whoever runs the install sees a notice first, and nothing goes out before the second day after that. To never send any, set `TELEMETRY=off` before you update.
- **Looking back.** Ten minutes after a longer chat went quiet, its nano looks back at it to learn from it. That takes [a request to its model or a few](costs.md). Turn it off in Settings, under Skills.
- **HTML that nanos make.** It can now load libraries and fonts from [a few well-known sites](security.md#html-that-nanos-make), which then see the address of whoever opens it. Turn that off in Settings, under Privacy.
- **What nanos remember.** They now save to memory without asking, also after reading something from outside. To be asked as before, [add a rule](security.md#when-nanos-ask-you).
- **When nanos ask.** New accounts start on Auto, where a model checks what a nano does and asks you when it isn't sure. Yours keeps the mode it has. If you're on Auto and never picked a checking model, you were asked about everything. Now [the model the nano uses](models.md#the-model-that-checks-actions) checks it. To be asked each time, choose Ask in Settings, under Approvals.
- **Files from calls and meetings.** Only the person they were for can open them now. Copies from before are still on the nano's computer. To get rid of them, have the nano delete them from `uploads`.
- **Node.js on their computers.** It's version 26 now, with npm 12, which only runs a package's install scripts if they're allowed, for example with `--allow-scripts`.

## If you built it before 0.1.0

These changed for your nanos before the first release, and count once:

- **Web search.** Nanocrew now comes with [a search of its own](web-search.md#the-built-in-search). If you never saved a choice in Settings, under Web search, searches go there from now on. Before, their words went to Keenable, which you can still choose. The same goes for others on your install while you pay for a service and don't share it. If you run Nanocrew without its image, search is off until you choose a service.
- **Reading pages.** Nanos read pages without opening their browser, also when their computer has no internet access. [When a nano may read a page](web-search.md#when-a-nano-may-read-a-page) depends on your mode and your rules for opening pages and for sites. A rule that always allows opening pages doesn't count for a nano without internet access, because until now it couldn't go anywhere.
- **Memory.** Memories saved before Nanocrew marked them aren't marked as unchecked, even if a nano saved them after reading something from outside. Look through shared memory once, because all your nanos read it.
- **What their computers have.** Without `SANDBOX_IMAGE`, `SANDBOX_MEMORY` and `SANDBOX_PROCESSES`, they were plain Debian with 512 MB. Now they have [tools for code and documents, and a desktop](computers.md), and may use up to 4 GB each. That's about 1.2 GB to download. Files in `/workspace` stay, but what a nano installed elsewhere doesn't. To keep them as they were, set `SANDBOX_IMAGE=debian:trixie-slim` and `SANDBOX_MEMORY=512m` before you update.
- **Internet access.** Computers [at a provider](places.md) now have it unless you set `SANDBOX_NETWORK`. Set `SANDBOX_NETWORK=none` before you update to keep them offline. On your own machine they stay offline.
- **The image of their computers.** With `SANDBOX_IMAGE=ghcr.io/timborovkov/…`, nanos now [move to each new version by themselves](computers.md#keep-the-image-up-to-date). If you named one by its digest, with `@sha256:…`, take that off to get this too.
- **Computers.** They're [replaced once](computers.md#when-a-computer-is-replaced). With an older image, also read [what changes with a newer one](computers.md#if-you-have-an-older-image).

## One server at a time

Only one server can use a database. A new one waits up to 30 seconds for the old one to stop, and then refuses to start. Commands like `backup` work beside a running server. `restore` doesn't, so stop the server first. Stop it before `migrate` too, or restart it right after: a server that was started before the migrations expects the old database, and can't finish what nanos are working on until it's restarted.
