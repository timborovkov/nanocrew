#!/bin/bash
# Moves the SearXNG in Nanocrew's image to the newest version that has been out for five days, like
# Dependabot does for the rest, so a bad one is likely noticed before it gets here. Prints the old and the
# new commit, or nothing if there's nothing to do. Needs git and uv.
set -euo pipefail

cd "$(dirname "$0")/../.."
source=https://github.com/searxng/searxng
wait='5 days ago'

old=$(sed --quiet --regexp-extended "s|^ADD $source\.git#([0-9a-f]{40}) .*|\1|p" Dockerfile)
[[ -n "$old" ]] || { echo "Dockerfile doesn't say which SearXNG it has." >&2; exit 1; }

clone=$(mktemp --directory)
trap 'rm --recursive --force "$clone"' EXIT
git clone --quiet --bare --filter=blob:none "$source" "$clone"
new=$(git -C "$clone" log -1 --first-parent --before="$wait" --format=%H)

# The one that's here may be newer still, or there's nothing new but translations and docs.
if git -C "$clone" merge-base --is-ancestor "$new" "$old" ||
    git -C "$clone" diff --quiet "$old" "$new" -- searx requirements.txt requirements-server.txt ':!searx/translations'; then
    exit
fi

version="$(TZ=UTC git -C "$clone" show --no-patch --date=format-local:%Y.%-m.%-d --format=%cd "$new")+${new:0:9}"
sed --in-place --regexp-extended \
    "s|$old|$new|g; s|(= \")[0-9.]+\+[0-9a-f]{9}(\\\\\")|\1$version\2|; s|(= \")[0-9.]+\+[0-9a-f]{9}(\")|\1$version\2|" Dockerfile
[[ $(grep --count --fixed-strings "$new" Dockerfile) == 2 ]] && grep --quiet --fixed-strings "\"$version\"" Dockerfile

list=docker/search/requirements.txt
{
    grep '^#' "$list"
    {
        git -C "$clone" show "$new:requirements.txt"
        git -C "$clone" show "$new:requirements-server.txt"
    } | uv pip compile - --quiet --universal --python-version 3.13 --only-binary :all: --generate-hashes \
        --no-annotate --no-header --exclude-newer "$(date --utc --date="$wait" +%FT%TZ)"
} > "$clone/requirements.txt"
cp "$clone/requirements.txt" "$list"

echo "$old $new"
