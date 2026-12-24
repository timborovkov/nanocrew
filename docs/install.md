# Install Nanocrew on your computer

For a server that others can reach, follow [Run it on a server](server.md) instead.

You need:

- [Docker](https://docs.docker.com/get-started/get-docker/). `docker compose version` has to say 2.24 or newer. On Windows, run the commands in [WSL](https://docs.docker.com/desktop/features/wsl/), not in PowerShell.
- A model for your nanos: an API key from a provider, a ChatGPT plan, or a server such as [Ollama](https://ollama.com).

> [!WARNING]
> Nanocrew controls Docker on your machine, to give each nano a container. **That amounts to root on the machine.** Read [what that means](security.md#the-machine) first.

## Build it and start it

There's no release to download yet, so for now you build it from source. That needs 4 GB of free memory and 10 GB of disk space, and takes about 10 minutes on four cores. Docker Desktop has limits of its own for both, in its settings under Resources. On Windows, the one for memory is [in WSL's settings](https://learn.microsoft.com/windows/wsl/wsl-config).

```sh
git clone https://github.com/timborovkov/nanocrew && cd nanocrew
printf 'COMPOSE_FILE=compose.yaml:compose.build.yaml\nCOMPOSE_PATH_SEPARATOR=:\n' >> .env
chmod 600 .env
docker compose up --build --detach --wait
```

The lines in `.env` make every `docker compose` command use your own build. `.env` can hold secrets, and `chmod 600` makes sure that only you can read it.

Open <http://localhost:8000> and sign up. The first account owns the install, and sign-up closes after that. Then [connect a model](models.md) in Settings, under Models, and hire your first nano.

If something else uses port 8000, set `NANOCREW_PORT` to another one in `.env`. [Settings](configure.md) says how, and lists the others.

Install it once per machine. A second folder with the same `compose.yaml` controls the same Nanocrew, not another one.

## If it doesn't start

- **"permission denied" on Docker's socket**, on Linux: your user may not use Docker yet. Run `sudo usermod -aG docker $USER`, then log out and in again. That gives your user [as much power as root](https://docs.docker.com/engine/install/linux-postinstall/).
- **The build stops without a clear reason,** or something was "killed": it ran out of memory. Raise Docker Desktop's limit, or close other programs.
- For anything else, `docker compose logs nanocrew` says why.

## Look after it

- `docker compose logs --follow nanocrew` shows what it's doing.
- `docker compose down` stops it and keeps everything. Adding `--volumes` deletes the database, the key and the backups.
- Nanos' computers are containers and volumes of their own, called `nanocrew-` and an ID. `docker compose down` leaves them alone.
- [Back it up](backups.md), and [update it](updates.md).

## Next

Nanos start with a plain computer without internet access. They can already search the web: the words go to [Keenable](https://keenable.ai), a free service, along with your address on the internet. [Web search](web-search.md) says what it keeps, and how to choose another service or turn search off. [Give them more tools, a browser or a desktop](computers.md) when they need it.
