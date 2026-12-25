#!/bin/sh
# Runs SearXNG for as long as Nanocrew holds the pipe it gets here open, and waits for that without
# using anything. So a server that never searches doesn't pay for it, and it ends with Nanocrew.
set -u

cd /opt/searxng || exit
export SEARXNG_SETTINGS_PATH=/opt/searxng/settings.yml PYTHONDONTWRITEBYTECODE=1

while :; do
    # This waits until Nanocrew opens the other end...
    exec 3< "$1"

    # In a group of its own, so all of it can be ended. It starts again if it breaks off.
    # shellcheck disable=SC2016
    setsid sh -c 'while :; do
        SEARXNG_SECRET=$(head -c 32 /dev/urandom | base64) .venv/bin/granian --interface wsgi --no-ws \
            --blocking-threads 8 --host 127.0.0.1 --port 18088 searx.webapp:app
        sleep 1
    done' 3<&- &
    running=$!

    # Nanocrew never writes anything, so this ends when it lets go.
    cat <&3 > /dev/null
    kill -s TERM -- "-$running" || kill "$running"
    wait "$running"
    exec 3<&-
done
