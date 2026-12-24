# Install Nanocrew on your computer

For a server that others can reach, follow [Run it on a server](server.md) instead.

You need:

- [Docker](https://docs.docker.com/get-started/get-docker/). `docker compose version` has to say 2.24 or newer. On Windows, run the commands in [WSL](https://docs.docker.com/desktop/features/wsl/), not in PowerShell.
- A model for your nanos: an API key from a provider, a ChatGPT plan, or a server such as [Ollama](https://ollama.com).

> [!WARNING]
> Nanocrew controls Docker on your machine, to give each nano a container. **That amounts to root on the machine**, so run it only where that's fine.

## Build it and start it

There's no release to download yet, so for now you build it from source. That needs 4 GB of free memory and 10 GB of disk space, and takes about 10 minutes on four cores.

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

## Once there's a release

Then this is all it takes. Until then it fails, because there's nothing to download:

```sh
mkdir nanocrew && cd nanocrew
curl -fsSLO https://raw.githubusercontent.com/timborovkov/nanocrew/main/compose.yaml
docker compose up --detach --wait
```

## Look after it

- `docker compose logs --follow nanocrew` shows what it's doing.
- `docker compose down` stops it and keeps everything. Adding `--volumes` deletes the database, the key and the backups.
- Nanos' computers are containers and volumes of their own, called `nanocrew-` and an ID. `docker compose down` leaves them alone.
- [Back it up](backups.md), and [update it](updates.md).

## Next

Nanos start with a plain computer without internet access. They can already search the web. [Give them more tools, a browser or a desktop](computers.md) when they need it.
