#!/bin/sh
# `ssh` and `scp` without the token for GitHub, which they don't need. A shared connection outlives its command.
unset GH_TOKEN
exec "/usr/bin/${0##*/}" "$@"
