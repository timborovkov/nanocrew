# Install Nanocrew on your computer

For a server that others can reach, follow [Run it on a server](server.md) instead.

You need:

- [Docker](https://docs.docker.com/get-started/get-docker/). `docker compose version` has to say 2.24 or newer. On Windows, run the commands in [WSL](https://docs.docker.com/desktop/features/wsl/), not in PowerShell.
- A model for your nanos: an API key from a provider, a ChatGPT plan, or a server such as [Ollama](https://ollama.com).

> [!WARNING]
> Nanocrew controls Docker on your machine, to give each nano a container. **That amounts to root on the machine.** Read [what that means](security.md#the-machine) first.

## Start it

You need about 8 GB of free disk space. Make a folder for Nanocrew, download its `compose.yaml` and start it:

```sh
mkdir nanocrew && cd nanocrew
curl --fail --location --remote-name https://github.com/timborovkov/nanocrew/releases/latest/download/compose.yaml
docker compose up --detach --wait
```

Open <http://localhost:8000> and sign up. The first account owns the install, and sign-up closes after that.

Nanocrew then takes you through the rest: [connect a model](models.md) and try it, see whether your nanos can have computers, connect apps if you like, and hire your first nano. You can skip any of it. What's left waits in the sidebar, under Finish setting up, until it's done or you put it away. All of it is in Settings too.

If something else uses port 8000, set `NANOCREW_PORT` to another one in a file called `.env` beside `compose.yaml`. [Settings](configure.md) says how, and lists the others.

Install it once per machine. A second folder with the same `compose.yaml` controls the same Nanocrew, not another one.

## If it doesn't start

- **"permission denied" on Docker's socket**, on Linux: your user may not use Docker yet. Run `sudo usermod -aG docker $USER`, then log out and in again. That gives your user [as much power as root](https://docs.docker.com/engine/install/linux-postinstall/).
- For anything else, `docker compose logs nanocrew` says why.

## Look after it

- `docker compose logs --follow nanocrew` shows what it's doing.
- `docker compose down` stops it and keeps everything. Adding `--volumes` deletes the database, the key and the backups.
- Nanos' computers are containers and volumes of their own, called `nanocrew-` and an ID. `docker compose down` leaves them alone.
- [Back it up](backups.md), and [update it](updates.md).

## Next

Each nano has a [computer](computers.md) with tools for code and documents, and a desktop. It has no internet access yet, which its browser needs: [turn that on](computers.md#internet-access) if you want it. Nanos can already search the web: Nanocrew comes with a search of its own, which asks Google and DuckDuckGo without saying who asks. [Web search](web-search.md) says what they get, and how to choose another service or turn search off.

## Build it yourself

Instead of downloading an image, you can build it from source. That needs 4 GB of free memory and 10 GB of disk space, and takes 10 to 20 minutes on four cores. Building it again after an update is usually faster. Docker Desktop has limits of its own for both, in its settings under Resources. On Windows, the one for memory is [in WSL's settings](https://learn.microsoft.com/windows/wsl/wsl-config).

```sh
git clone https://github.com/timborovkov/nanocrew && cd nanocrew
printf 'COMPOSE_FILE=compose.yaml:compose.build.yaml\nCOMPOSE_PATH_SEPARATOR=:\n' >> .env
chmod 600 .env
docker compose up --build --detach --wait
```

The lines in `.env` make every `docker compose` command use your own build. `.env` can hold secrets, and `chmod 600` makes sure that only you can read it.

This builds what's on `main`, which can be newer than the latest release. For exactly a release, run `git checkout v0.3.3` before the last line, with the version you want.

If the build stops without a clear reason, or something was "killed", it ran out of memory. Raise Docker Desktop's limit, or close other programs.
