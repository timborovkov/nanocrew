"""Whether the search in Nanocrew's image starts, keeps to itself and stops. Runs as root inside it."""

import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

PIPE = os.environ["BUILT_IN_SEARCH"]


def answers():
    try:
        return urllib.request.urlopen("http://127.0.0.1:18088/healthz", timeout=2).read() == b"OK"
    except OSError:
        return False


def becomes(wanted):
    for _ in range(60):
        if answers() == wanted:
            return True
        time.sleep(0.5)
    return False


def processes():
    """What the search consists of, and who runs it."""
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{pid}/cmdline", "rb") as command:
                if b"searx" in command.read():
                    yield pid, os.stat(f"/proc/{pid}").st_uid
        except OSError:
            pass


def as_search(*command):
    """What the search's own user gets from a command."""
    user = ["setpriv", "--reuid", "searxng", "--regid", "searxng", "--clear-groups"]
    return subprocess.run([*user, *command], capture_output=True, check=False)


def search(words):
    """What really searching finds, in a line."""
    address = "http://127.0.0.1:18088/search?" + urllib.parse.urlencode({"q": words, "format": "json"})
    found = json.load(urllib.request.urlopen(address, timeout=30))
    silent = [": ".join(engine) for engine in found["unresponsive_engines"]]
    return f"{len(found['results'])} results for “{words}”. Without an answer: {', '.join(silent) or 'none'}."


searched = False

# Twice, because it has to wait for the next time too.
for _ in range(2):
    assert not answers(), "It runs before anyone wants it."
    pipe = os.open(PIPE, os.O_RDWR)
    assert becomes(True), "It never started."

    running = list(processes())
    owner = os.stat("/app/storage").st_uid
    assert running and all(uid not in (0, owner) for _, uid in running), running
    for pid, _ in running:
        assert b"APP_" not in as_search("cat", f"/proc/{pid}/environ").stdout, "It got Nanocrew's settings."

    # Who gets the words, as docs/web-search.md says, and nothing that asks anyone else.
    config = json.load(urllib.request.urlopen("http://127.0.0.1:18088/config", timeout=5))
    engines = {engine["name"] for engine in config["engines"] if engine["enabled"]}
    assert engines == {"google cse", "duckduckgo"}, engines
    assert config["plugins"] == [], config["plugins"]

    # Without a word there's nothing to look for, but it says so in JSON.
    try:
        urllib.request.urlopen("http://127.0.0.1:18088/search?q=&format=json", timeout=5)
    except urllib.error.HTTPError as refused:
        assert refused.code == 400, "It doesn't answer in JSON."

    # Only asked for once, and never a reason to fail, because search engines refuse whole cloud providers.
    if "search" in sys.argv and not searched:
        searched = True
        print(search("how long do oats keep"))

    os.close(pipe)
    assert becomes(False), "It never stopped."
    time.sleep(1)

assert as_search("ls", "/app/storage").returncode != 0, "It can read what Nanocrew saved."
assert as_search("cat", "/proc/1/environ").returncode != 0, "It can read Nanocrew's settings."
