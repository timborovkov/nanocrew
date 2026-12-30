#!/bin/sh
# Whether a connection may stay open after its command. Not outside of a run, where nothing would end it, and
# not with someone's token, which what stays open would keep.
[ -n "$NANOCREW_RUN" ] && [ -z "$GH_TOKEN" ]
