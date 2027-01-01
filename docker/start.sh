#!/bin/sh
# Starts Nanocrew in its image, or runs one of its commands, like `start.sh backup`. Hosts like Railway give the volume to root, so only this part runs as root.
set -eu

cd /app

# Railway says which address it gave this, and only its proxy can reach it from outside.
if [ -n "${RAILWAY_PUBLIC_DOMAIN:-}" ]; then
    export APP_URL="${APP_URL:-https://$RAILWAY_PUBLIC_DOMAIN}"
    export TRUSTED_PROXIES="${TRUSTED_PROXIES:-*}"
fi

mkdir -p storage/app storage/logs

# A restore holds this lock. The database can't be touched meanwhile, so don't even migrate.
lock=storage/app/database.sqlite.server-lock
if [ $# -eq 0 ] && grep --quiet restoring "$lock" 2>/dev/null && ! flock --nonblock "$lock" true; then
    echo "A backup is being restored. Start Nanocrew again once that's done." >&2
    exit 1
fi

# A restore puts its key in place right after its database. If it was killed in between, finish that.
ready=storage/app/.restoring
if [ -s "$ready/app.key" ] && [ ! -e "$ready/database.sqlite" ]; then
    # The key that's there may be the only copy, so it's kept...
    old="storage/app/app.key.old-$(date +%Y%m%d-%H%M%S-%N)"

    if [ -s storage/app/app.key ] && ! cmp --quiet "$ready/app.key" storage/app/app.key; then
        ln storage/app/app.key "$old" || { echo "The old key can't be kept, so the restored one isn't in place yet. Rename storage/app/app.key yourself, and start again." >&2; exit 1; }
    fi

    mv "$ready/app.key" storage/app/app.key || { rm --force "$old"; exit 1; }
fi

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
# The search beside it runs as someone else, who has no business in there.
chmod o-rwx storage
export SERVER_PORT="${PORT:-8000}"

# Every thread holds on to memory it's done with, and a host like Railway shows a small server dozens of cores.
# So a few threads are enough, and what they free goes back to the machine at once.
cores=$(nproc)
export TOKIO_WORKER_THREADS="${TOKIO_WORKER_THREADS:-$((cores < 4 ? cores : 4))}"
export MIMALLOC_PURGE_DELAY="${MIMALLOC_PURGE_DELAY:-0}"

# With the machine's Docker handed in, nanocrew needs the group its socket belongs to there.
groups=--init-groups
if [ $# -eq 0 ] && [ -d /var/run/docker.sock ]; then
    echo "There's no Docker socket where DOCKER_SOCKET says, so nanos can't have computers. Docker made an empty folder there instead. Delete it, correct DOCKER_SOCKET in .env, and start again. \`docker context inspect\` shows where the socket is." >&2
    exit 1
fi
if [ -S /var/run/docker.sock ]; then
    groups="--groups=$(stat --format %g /var/run/docker.sock)"
fi

if [ $# -gt 0 ]; then
    exec setpriv --reuid nanocrew --regid nanocrew "$groups" ./nanocrew "$@"
fi

# The search that comes with Nanocrew reads what strangers wrote, so it's a user of its own that gets none
# of the settings here. It waits until Nanocrew opens this pipe. What it prints has the words of searches.
if [ -n "${BUILT_IN_SEARCH:-}" ]; then
    mkdir -p "$(dirname "$BUILT_IN_SEARCH")"
    rm -f "$BUILT_IN_SEARCH"
    mkfifo --mode 640 "$BUILT_IN_SEARCH"
    chown nanocrew:searxng "$BUILT_IN_SEARCH"
    env -i PATH="$PATH" setpriv --reuid searxng --regid searxng --clear-groups --no-new-privs --bounding-set=-all \
        /opt/searxng/serve.sh "$BUILT_IN_SEARCH" > /dev/null 2>&1 &
fi

exec setpriv --reuid nanocrew --regid nanocrew "$groups" sh -c './nanocrew migrate --force && exec ./nanocrew serve'
