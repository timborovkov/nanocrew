#!/bin/sh
# Builds what the image has besides Nanocrew, and checks the search in it. Prints what a real search finds.
set -eu

cd "$(dirname "$0")/../.."
docker build --quiet --target runtime --tag nanocrew-search . > /dev/null

# Stands in for Nanocrew, which does nothing for this but wait.
container=$(docker run --detach --rm nanocrew-search sh -c \
    'printf "#!/bin/sh\n[ \$1 != serve ] || exec sleep 600\n" > nanocrew && chmod +x nanocrew && exec ./start.sh')
trap 'docker stop --time 1 "$container" > /dev/null' EXIT

# start.sh makes the pipe a moment after it starts.
docker exec "$container" sh -c 'for _ in 1 2 3 4 5 6 7 8 9 10; do [ ! -p "$BUILT_IN_SEARCH" ] || exit 0; sleep 1; done; exit 1'
docker exec --interactive "$container" python3 - search < docker/search/check.py
