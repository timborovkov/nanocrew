# Run Nanocrew on a server

You need a server with [Docker](https://docs.docker.com/engine/install/), and a domain that points to it. Ports 80 and 443 must be open. `docker compose version` has to say 2.24 or newer. Do these steps before you start Nanocrew for the first time, so that nobody else can claim it.

> [!WARNING]
> Give Nanocrew a server of its own, without anything else you care about. It controls Docker there, so [whoever breaks into it has the whole server](security.md#the-machine).

## Set it up

Make a folder for Nanocrew, download its `compose.yaml`, and make a code that keeps strangers from signing up first:

```sh
mkdir nanocrew && cd nanocrew
curl --fail --location --remote-name https://github.com/timborovkov/nanocrew/releases/latest/download/compose.yaml
touch .env && chmod 600 .env
echo "SIGN_UP_CODE=$(head -c 16 /dev/urandom | base64)" >> .env
```

Look into `.env`: there has to be a long code after `SIGN_UP_CODE=`. Then add your domain to that file, without anything after it, not even a `/`:

```sh
APP_URL=https://nanos.example.com
COMPOSE_PROFILES=https
```

`COMPOSE_PROFILES=https` also starts [Caddy](https://caddyserver.com), which gets a certificate for that domain and renews it. Then start it:

```sh
docker compose up --detach --wait
```

This only waits for Nanocrew, not for the certificate. If your domain doesn't open, `docker compose logs caddy` says why. Usually the domain doesn't point to this server yet, or a firewall blocks port 80 or 443.

Open your domain and sign up with the code from `.env`. With an `https://` address, nobody can sign up first without one. The first account owns the install. After that the code no longer matters, and nobody else can sign up.

Nanocrew itself is only published on `127.0.0.1`. Keep it that way: Docker opens the ports it publishes past firewalls like `ufw`.

All other settings are in [Settings in `.env`](configure.md). You can also [build Nanocrew yourself](install.md#build-it-yourself) instead of downloading its image.

## Your own proxy

Leave `https` out of `COMPOSE_PROFILES`, and let your proxy pass requests on to `127.0.0.1:8000`, WebSockets too. The live view of a nano's browser needs those. To Nanocrew they come from Docker's gateway, so set:

```sh
TRUSTED_PROXIES=10.213.47.1
```

Without it, everyone seems to have the same address. So one person guessing passwords, passkeys or webhook keys counts for all, someone with a copy of your cookies can keep you from confirming that it's you, one stranger can take all the room for new connections from people's own computers and from the phone company, and visits to shared pages have no limit. Nanocrew believes what these addresses say about where a request comes from, so list only your own.

If something on your network already uses `10.213.47.0/24`, change the addresses at the end of `compose.yaml`, and Caddy's.

## Nanos with internet access

A nano's computer starts out offline, and nanos can still [search the web and read pages](web-search.md). If you connect their computers to the internet, they can also reach the server, everything on its private network, and on a cloud server addresses like `169.254.169.254`, which can hand out the server's credentials. So give them a network of their own first, and block those.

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

Like [on your own computer](install.md#look-after-it): see its log, stop it, [back it up](backups.md) and [update it](updates.md). Install it once per server.

## Keep nanos from filling the disk

A nano's computer has limits for memory and processors, but none for the disk, because Docker has none for the volumes that hold its files. If a nano fills the disk, Nanocrew can't save anything either, and everything else on the server has the same problem.

- Watch how much is free, and see which nano takes how much with `docker system df --verbose`. Its volumes begin with the name of its computer. You can delete files in the nano's terminal, or reset its computer, which deletes all of them.
- If something else on the server matters, [give Docker a disk or partition of its own](https://docs.docker.com/engine/daemon/#daemon-data-directory) with `data-root`. Then a nano can only fill that one. Nanocrew's own data is there too, so copy your [backups](backups.md) somewhere else.
- [At a provider](places.md), each nano has a machine of its own, and can only fill that one.
