# A nano's computer with a web browser. Build it from the root of the repository:
#
#     docker build --tag nanocrew-browser docker/browser

FROM scratch AS agent-amd64
ADD --chmod=755 --checksum=sha256:399c7e9f06bd29aa933fdf25c0bd958eea06927fc0ce6f536ba6347aabd64628 \
    https://github.com/vercel-labs/agent-browser/releases/download/v0.41.0/agent-browser-linux-x64 /agent-browser

FROM scratch AS agent-arm64
ADD --chmod=755 --checksum=sha256:e196e9cabe6cb1b01bd5912973628361b9f40a332683a12426abad007f0d3589 \
    https://github.com/vercel-labs/agent-browser/releases/download/v0.41.0/agent-browser-linux-arm64 /agent-browser

FROM agent-${TARGETARCH} AS agent

FROM debian:trixie-slim

# Lets Nanocrew see that this image has a browser.
LABEL nanocrew.browser="1"

RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates chromium-headless-shell fonts-liberation \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --uid 1000 browser \
    && echo '{}' > /etc/agent-browser.json

COPY --from=agent /agent-browser /usr/local/bin/agent-browser

# Chromium's own sandbox needs extra privileges that a nano's container never gets, so the container
# is the boundary. The browser also runs as its own user, which can't change the nano's files.
ENV AGENT_BROWSER_CONFIG=/etc/agent-browser.json \
    AGENT_BROWSER_EXECUTABLE_PATH=/usr/bin/chromium-headless-shell \
    AGENT_BROWSER_ARGS=--no-sandbox,--disable-dev-shm-usage \
    AGENT_BROWSER_IDLE_TIMEOUT_MS=600000 \
    AGENT_BROWSER_NO_WEBMCP=1 \
    AGENT_BROWSER_SCREENSHOT_FORMAT=jpeg \
    AGENT_BROWSER_SCREENSHOT_QUALITY=80
