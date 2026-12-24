# Run Nanocrew on a server

You need a server with [Docker](https://docs.docker.com/engine/install/), and a domain that points to it. Ports 80 and 443 must be open. `docker compose version` has to say 2.24 or newer. Do these steps before you start Nanocrew for the first time, so that nobody else can claim it.

> [!WARNING]
> Nanocrew uses the server's Docker, through its socket. The app doesn't run as root in its container, but its user can open that socket, and whoever can do that has root on the server. So someone who breaks into Nanocrew has the whole machine. Give it a server of its own, without anything else you care about.

## Set it up

There's no release to download yet, so for now you need a copy of the repository, and build Nanocrew from it. That needs 4 GB of free memory and 10 GB of disk space, and takes about 10 minutes on four cores.

```sh
git clone https://github.com/timborovkov/nanocrew && cd nanocrew
touch .env && chmod 600 .env
echo "SIGN_UP_CODE=$(head -c 16 /dev/urandom | base64)" >> .env
printf 'COMPOSE_FILE=compose.yaml:compose.build.yaml\nCOMPOSE_PATH_SEPARATOR=:\n' >> .env
```

Once there's a release, you only need one file from it:

```sh
mkdir nanocrew && cd nanocrew
curl -fsSLO https://raw.githubusercontent.com/timborovkov/nanocrew/main/compose.yaml
touch .env && chmod 600 .env
echo "SIGN_UP_CODE=$(head -c 16 /dev/urandom | base64)" >> .env
```

Look into `.env`: there has to be a long code after `SIGN_UP_CODE=`. Then add your domain to that file, without anything after it, not even a `/`:

```sh
APP_URL=https://nanos.example.com
COMPOSE_PROFILES=https
```

`COMPOSE_PROFILES=https` also starts [Caddy](https://caddyserver.com), which gets a certificate for that domain and renews it. Then start it. Leave out `--build` if you use a release:

```sh
docker compose up --build --detach --wait
```

This only waits for Nanocrew, not for the certificate. If your domain doesn't open, `docker compose logs caddy` says why. Usually the domain doesn't point to this server yet, or a firewall blocks port 80 or 443.

Open your domain and sign up with the code from `.env`. With an `https://` address, nobody can sign up first without one. The first account owns the install. After that the code no longer matters, and nobody else can sign up.

Nanocrew itself is only published on `127.0.0.1`. Keep it that way: Docker opens the ports it publishes past firewalls like `ufw`.

## Settings

Put them in `.env`, and run `docker compose up --detach --wait` again.

| Setting                                              | What it does                                                                                                                                               |
| ---------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `APP_URL`                                            | The address people open. Webhook addresses start with it, [passkeys](#passkeys) only work there, and with `https://` the login cookie is only sent safely. |
| `SIGN_UP_CODE`                                       | What the first person has to enter to sign up. Needed when `APP_URL` starts with `https://`.                                                               |
| `ALLOW_REGISTRATION`                                 | `true` lets anyone who finds the page sign up. You don't need it to [invite people](../README.md#share-it-with-others).                                    |
| `TRUSTED_PROXIES`                                    | The proxies in front, if you use your own instead of the Caddy that comes with it.                                                                         |
| `NANOCREW_VERSION`                                   | The version to run, like `0.1.0`. Without it you get the newest one.                                                                                       |
| `COMPOSE_PROFILES`                                   | What else to start: `https` for Caddy, `search` for [your own web search](#your-own-web-search), or `https,search`.                                        |
| `NANOCREW_PORT`                                      | The port on `127.0.0.1`, if 8000 is taken.                                                                                                                 |
| `DOCKER_SOCKET`                                      | Where Docker's socket is, if not at `/var/run/docker.sock`. Rootless Docker has it elsewhere.                                                              |
| `SANDBOX_IMAGE`, `SANDBOX_NETWORK`, `SANDBOX_MEMORY` | What nanos' computers are like. See [the README](../README.md#give-nanos-more-tools).                                                                      |
| `ANTHROPIC_API_KEY`                                  | A model for the first account. You can also connect one in Settings, under Models.                                                                         |
| `SHARE_SERVER_MODEL`                                 | `true` lets everyone on the install use that model, at your cost.                                                                                          |

`APP_KEY` isn't in the list. Nanocrew makes one on its first start and keeps it with its data.

### Your own proxy

Leave `https` out of `COMPOSE_PROFILES`, and let your proxy pass requests on to `127.0.0.1:8000`, WebSockets too. The live view of a nano's browser needs those. To Nanocrew they come from Docker's gateway, so set:

```sh
TRUSTED_PROXIES=10.213.47.1
```

Without it, everyone seems to have the same address, one person guessing webhook keys, passwords or passkeys counts for all who do, someone who has a copy of your cookies can keep you from confirming that it's you, and visits to shared pages have no limit. Nanocrew believes what these addresses say about where a request comes from, so list only your own.

If something on your network already uses `10.213.47.0/24`, change the addresses at the end of `compose.yaml`, and Caddy's.

### Passkeys

People can add passkeys in Settings, under Login, and use them instead of their password. The password always keeps working. There's nothing to set up, but browsers only allow passkeys where `APP_URL` is one of these:

- an `https://` address with a name, such as `https://nanos.example.com`. The certificate has to be one the browser trusts
- `http://localhost`, with any port

At a plain `http://` address or an IP address there are none, and people log in with their password.

`APP_URL` has to be exactly what people open, with the port if there is one. Behind a proxy that's the outside address. Nanocrew only goes by that setting, never by what a request says, and offers no passkeys on pages opened at another address.

A passkey belongs to the name it was made for. If you move Nanocrew to another one, the old passkeys stop working there. People log in with their password and add new ones. The old ones stay in the list, and work again if you move back.

## Your own web search

Nanos search the web with [Keenable](https://keenable.ai), which is free and needs no key. It gets the words of every search and this server's address, keeps them without a fixed limit, and may use them to improve its service.

To keep searches to yourself, run [SearXNG](https://docs.searxng.org) next to Nanocrew. It asks search engines without saying who wants to know, though they still see your server's address. Add `search` to the profiles in `.env`, and run `docker compose up --detach --wait` again:

```sh
COMPOSE_PROFILES=https,search
```

Then choose "Your own SearXNG" in Settings, under Web search, with the address `http://searxng:8080`. Only Nanocrew can reach it there. A SearXNG somewhere else works too, once `json` is in the `formats` under `search` in its `settings.yml`.

If it fails, nanos hear that the search failed. Their words never go to another service instead.

[Firecrawl](https://www.firecrawl.dev) is another choice there. With your own key it charges your account. Each request gets up to 10 paid searches and pages, together with everything it leads to, such as work for other nanos. It also reads pages that only let browsers in, and gets the address of those, unless they want someone to sign in or the address seems to have a key in it: a name such as `token`, `sig` or `code` in its query, or a long random part in its query or path. Without a key it's free, up to a limit a day that Firecrawl doesn't name. [Treg](https://treg.to) works the same with a key, and hands each request on to one of many services. Nanocrew never lets a single one cost more than one cent there.

If others use your install, their searches don't cost you anything unless you say so in Settings. Until then they go to Keenable, also when you pay for Firecrawl or Treg yourself.

## Nanos with internet access

A nano's computer starts out offline. It can still search the web and read pages, because Nanocrew does that itself, without going anywhere on your network. But the address of a page can carry anything along to whoever it leads to. So what happens then goes by the mode in Settings, under Approvals:

- **Ask:** you're asked before it reads a page, unless you chose Always allow for reading pages or for that site.
- **Auto:** a model checks the address first, and asks you if it isn't sure.
- **Never ask:** it can't read pages, because nobody would look. It can still search, and the words of a search only go to the search service. To let it read, choose another mode or give nanos internet access.

It can't save pictures from the web while it's offline, in any mode.

With internet access, nanos also read pages on Never ask. If you connect their computers to the internet, they can also reach the server, everything on its private network, and on a cloud server addresses like `169.254.169.254`, which can hand out the server's credentials. So give them a network of their own first, and block those.

1. Make the network. Nanos on it can't reach each other:

    ```sh
    docker network create nanos \
        --opt com.docker.network.bridge.name=nanos0 \
        --opt com.docker.network.bridge.enable_icc=false
    ```

2. Save this as `/usr/local/sbin/nanos-firewall`, and make it executable with `sudo chmod 755 /usr/local/sbin/nanos-firewall`:

    ```sh
    #!/bin/sh
    # Keeps nanos off this server and its private networks. They can still reach the internet.
    set -eu

    iptables -N NANOS 2>/dev/null || iptables -F NANOS
    for network in 10.0.0.0/8 100.64.0.0/10 168.63.129.16 169.254.0.0/16 172.16.0.0/12 192.0.0.0/24 192.168.0.0/16; do
        iptables -A NANOS -d "$network" -j DROP
    done

    iptables -C DOCKER-USER -i nanos0 -j NANOS 2>/dev/null || iptables -I DOCKER-USER -i nanos0 -j NANOS
    iptables -C INPUT -i nanos0 -j DROP 2>/dev/null || iptables -I INPUT -i nanos0 -j DROP
    ```

    If your private network uses other addresses, add them to the list.

3. Save this as `/etc/systemd/system/nanos-firewall.service`, so the rules are back after a restart:

    ```ini
    [Unit]
    After=docker.service
    Requires=docker.service
    PartOf=docker.service

    [Service]
    Type=oneshot
    RemainAfterExit=yes
    ExecStart=/usr/local/sbin/nanos-firewall

    [Install]
    WantedBy=docker.service
    ```

    Then `sudo systemctl enable --now nanos-firewall`.

4. Check it. The first command has to print a page, and the other two have to fail:

    ```sh
    docker run --rm --network nanos busybox wget -T 5 -qO- http://example.com
    docker run --rm --network nanos busybox wget -T 5 -qO- http://$(hostname -I | cut -d' ' -f1):22
    docker run --rm --network nanos busybox wget -T 5 -qO- http://169.254.169.254
    ```

5. Only now, set `SANDBOX_NETWORK=nanos` in `.env`, and run `docker compose up --detach --wait`.

This is for Docker's usual `iptables` rules and IPv4. If you turned on IPv6 for Docker's networks, or told Docker to use `nftables`, you need the same rules there. Reloading another firewall can remove these, so check again after you change one.

## Look after it

- Install it once per server. A second folder with the same `compose.yaml` controls the same Nanocrew, not another one.
- `docker compose logs --follow nanocrew` shows what it's doing.
- `docker compose down` stops it and keeps everything. Adding `--volumes` deletes the database, the key and the backups.
- Nanos' computers are containers and volumes of their own, called `nanocrew-` and an ID. `docker compose down` leaves them alone.
- [Back it up](backups.md), and [update it](updates.md).
