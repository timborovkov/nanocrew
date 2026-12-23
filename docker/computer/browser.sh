#!/bin/sh
# Starts Chromium for Nanocrew's own tools. See `pipe.py`.
unset LD_PRELOAD
exec python3 -I /usr/local/lib/nanocrew/pipe.py "$@"
