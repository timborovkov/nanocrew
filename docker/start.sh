#!/bin/sh
# Starts Nanocrew in its image, or runs one of its commands, like `start.sh backup`. Hosts like Railway give the volume to root, so only this part runs as root.
set -eu

mkdir -p storage/app storage/logs

# Without an APP_KEY, make one the first time and keep it. Saved provider keys can't be read without it.
if [ -z "${APP_KEY:-}" ]; then
    key=storage/app/app.key

    if [ ! -s "$key" ]; then
        (umask 077 && echo "base64:$(head -c 32 /dev/urandom | base64)" > "$key.new")
        mv "$key.new" "$key"
    fi

    APP_KEY=$(cat "$key")
    export APP_KEY
fi

chown -R nanocrew: storage
export SERVER_PORT="${PORT:-8000}"

# With the machine's Docker handed in, nanocrew needs the group its socket belongs to there.
groups=--init-groups
if [ -S /var/run/docker.sock ]; then
    groups="--groups=$(stat --format %g /var/run/docker.sock)"
fi

if [ $# -gt 0 ]; then
    exec setpriv --reuid nanocrew --regid nanocrew "$groups" ./nanocrew "$@"
fi

exec setpriv --reuid nanocrew --regid nanocrew "$groups" sh -c './nanocrew migrate --force && exec ./nanocrew serve'
