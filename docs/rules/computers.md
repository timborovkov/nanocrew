---
paths:
    - 'src/services/sandbox/**'
    - 'src/actions/{computers,places,bringing,tailnets,own_commands,printing}.rs'
    - 'src/ai/tools/{commands,files}.rs'
    - 'src/models/computer.rs'
    - 'src/http/handlers/{computer*,place*,queued_places,files,old_files,tailnets}.rs'
    - 'docker/computer/**'
    - 'resources/js/components/{computer,places}/**'
---

# Computers and where they are

- All lanes of a nano share its computer, so only `Progress::end_commands` and the runner's recovery decide how a run's commands end. While another lane is at work, only what carries the run's `NANOCREW_RUN` ends (`Sandbox::interrupt_run`). Otherwise the whole computer stops, as it does when that fails.
- Whatever reads a file on a computer to change it holds `Sandbox::hold_edits` until it's saved, and so does whatever replaces one for a nano. Commands don't wait for that.
- Run a command that belongs to a run with `run_for`, or it can't be found. If the whole computer stops while it runs, it says so in what the nano reads.
- A computer isn't replaced because of its image, memory or another setting while a command or a step is under way there, or someone controls it (`Sandbox::keep_on`). Who only watches holds back nothing, and a different network always replaces it, so one that's turned off is off.
- The home folder of `nano` is a volume of its own, `{name}-home`, because tools keep their tokens there. Leave it out of the files people see, of backups and of what `actions::bringing` copies. A new volume of a computer goes into `Docker::remove` and `Workspaces::volumes`.
- Nobody is asked before a file becomes a PDF (`actions::printing`), so the page that Chromium prints must never run a script, load anything or go to another page, neither on the web nor on the computer. Its policy has to stay the first thing in it, and pictures only get in as `data:`, from the workspace.
- Tailscale (`services/sandbox/tailnet.rs`) is off until someone connects a nano's computer with an auth key. The key goes to the script as its input, and is never saved, logged or on a command line. One without a tag is refused, because it would give a nano all that its owner may do.
- It runs as `tailscale`, with its state in `{name}-tailscale` and nothing let in. `nano` may use it, never change it or read its state, so never make `nano` its operator.
- `Computer::tailnet_by` says who connected it. A new computer has none, and `tailnets::leave` ends theirs when they leave the space.
- Known limit: a program that hides from that goes on until the computer stops. What a program that one run left there does later for another counts as the first one's, so stopping the other leaves it. A step of the browser or with a file that was under way may go on until its own time is up.
- `git` and `gh` can use the token of a GitHub connection (`actions::github_access`), once its owner turned that on (`on_computers`). Only a run for that person gets it, only for a nano that may use the connection, and not for work that a nano without it asked for. It goes to each command as its input, never on a command line or into a file, and `without_token` takes it out of what's shown.
- Whatever stays open of `ssh` for the next command (`docker/computer/shared-ssh.conf`) belongs to one run, never holds a token, and ends with the run. `KILL_RUN` finds it by the run at the end of its `ControlPath`, so change both together.
- `docker exec` leaves out the umask that a container with an init has, so `Docker` puts one before every script and command (`with_umask`). Otherwise all users there could change each other's files.
- `docker exec` sometimes never says that the input of a script ended. So a script that reads its input stops at a last line of its own, as `LOOK` does, or it waits until it's cut off.
- `SANDBOX_NETWORK=auto`, the default, is `none` on this machine and `bridge` at a provider, and only `Docker::new` settles that. Never make `bridge` the default here, where a nano could reach its owner's network with it.
- `Host` in `services::sandbox::docker` is one place a nano's container can be: on this machine, or in a machine of its own at a provider. Everything else about a computer is the same for all, so keep it that way.
- Looking at a computer must never wake its machine, and goes through `Docker::for_looking`, so it isn't what keeps one on either. Where a provider takes every command for use, `Looks` end after a while, so whatever decides something asks `Docker::is_running` instead. A screen counts as use there, because watching ends by itself.
- Whatever makes a start take time says so with `Start::is`, which pages show until the start is dropped.
- `actions::places` decides which place nanos use. The owner's choice wins, and without one the server's environment variables decide.
- A switch of place moves nothing: it holds `Runner::reserve` for every nano, and the old computers stay until the owner removes them. `Sandbox::close` keeps every computer from starting meanwhile, also one that nobody reserved, or it could stay on in an account nobody has a key for any more.
- `actions::bringing` copies files from an old computer, only when someone in the nano's space asks, or whoever runs the install does for all of them. Meanwhile no place changes and no old computer goes away. The archive is only ever unpacked inside the new container. A reset doesn't let them in again (`start_over_for`), or anyone could undo it.
- A computer is written down in `computers` before it's made, and crossed out once it's gone. `Sandbox` does both, so removing one always goes through it.
- A place its provider still has to prepare (`setup` in `computer_places`) is blocked until the `follow-place-setups` tick sees it's done.
- The disks that new machines on Railway start from (`railway/disks.rs`) are only ever made from the machine that was created for it in the same call, never from a nano's. An install only uses and deletes its own, which it knows by their names. Whatever goes wrong with one, a nano starts without it. Only a machine that was never on, or one from a disk without a single Docker volume, may be thrown away for that. One that Railway says failed can hold files, so only Reset deletes it.
- An image that names its registry and no digest is followed (`look_for_newer`): `prepare` asks the registry, and each computer downloads what's newer beside its work. Without an answer, everything stays as it is. An image that may only be on this machine is never looked for anywhere, and one that isn't `apart` isn't followed, because a move would lose what's outside `/workspace`.
- A computer goes on with an old image only if that's all that changed (`Docker::may_go_on`). A setting like the network, or an image that newly keeps commands from the browser, replaces it at once.
- Only whoever runs the install reads what a provider said, and only on a page (`places::told`). A nano never hears it (`told_in_chat`).
