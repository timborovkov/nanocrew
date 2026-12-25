#!/bin/sh
# Whether a machine is on the Tailscale network this computer is connected to, by its name or address.
tailscale status --json 2>/dev/null | jq --exit-status --arg host "$1" '
    .BackendState == "Running" and any(.Peer // {} | .[];
        (.DNSName | rtrimstr(".")) as $name
        | $name == $host or ($name | split(".")[0]) == $host or any(.TailscaleIPs // [] | .[]; . == $host))
' >/dev/null
