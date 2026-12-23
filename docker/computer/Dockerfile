# A nano's computer with a web browser and the tools it's likely to need. Without internet access it
# can't install any itself. Build it from the root of the repository:
#
#     docker build --tag nanocrew-computer docker/computer

FROM node:24-trixie-slim AS node

FROM scratch AS agent-amd64
ADD --chmod=755 --checksum=sha256:399c7e9f06bd29aa933fdf25c0bd958eea06927fc0ce6f536ba6347aabd64628 \
    https://github.com/vercel-labs/agent-browser/releases/download/v0.41.0/agent-browser-linux-x64 /agent-browser

FROM scratch AS agent-arm64
ADD --chmod=755 --checksum=sha256:e196e9cabe6cb1b01bd5912973628361b9f40a332683a12426abad007f0d3589 \
    https://github.com/vercel-labs/agent-browser/releases/download/v0.41.0/agent-browser-linux-arm64 /agent-browser

FROM agent-${TARGETARCH} AS agent

# For PowerPoint files. Debian only has what it needs, not the library itself.
FROM scratch AS pptx
ADD --checksum=sha256:160838e0b8565a8b1f67947675886e9fea18aa5e795db7ae531606d68e785cba \
    https://files.pythonhosted.org/packages/d9/4f/00be2196329ebbff56ce564aa94efb0fbc828d00de250b1980de1a34ab49/python_pptx-1.0.2-py3-none-any.whl /

FROM debian:trixie-slim AS ports
RUN apt-get update && apt-get install --yes --no-install-recommends gcc libc6-dev
COPY no_ports.c /
RUN gcc -O2 -Wall -Werror -shared -fPIC -o /no_ports.so /no_ports.c

FROM debian:trixie-slim

# Lets Nanocrew see that this image has a browser.
LABEL nanocrew.browser="1"

RUN apt-get update \
    && apt-get install --yes --no-install-recommends \
        bzip2 ca-certificates chromium curl file fonts-dejavu-core fonts-liberation \
        git jq less libatomic1 make matchbox-window-manager openssh-client patch poppler-utils procps python3 python3-bs4 \
        python3-docx python3-httpx python3-lxml python3-matplotlib python3-numpy python3-openpyxl \
        python3-pandas python3-pil python3-pip python3-pypdf python3-pytest python3-reportlab \
        python3-requests python3-typing-extensions python3-venv python3-xlrd python3-xlsxwriter \
        python3-yaml ripgrep rsync sqlite3 tigervnc-standalone-server tree unzip wget xvfb \
        xz-utils zip \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --uid 1000 browser \
    && echo '{}' > /etc/agent-browser.json

COPY --from=agent /agent-browser /usr/local/bin/agent-browser
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules/npm /usr/local/lib/node_modules/npm
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
    && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx

COPY --from=pptx / /tmp/pptx
RUN pip install --break-system-packages --no-cache-dir --no-deps --no-index --root-user-action ignore /tmp/pptx/*.whl \
    && rm -r /tmp/pptx

# A nano's commands run as a user of their own, so they can't get to the browser or change what it uses.
# The label lets Nanocrew see that. Only root could change the files below, and nothing runs as root.
LABEL nanocrew.apart="1"
RUN useradd --create-home --uid 1001 --shell /bin/bash nano \
    && chmod 700 /home/browser /home/nano \
    && install --directory --mode 1777 /tmp/.X11-unix \
    && install --directory /usr/local/lib/nanocrew
COPY --chmod=644 pipe.py /usr/local/lib/nanocrew/pipe.py
COPY --chmod=755 browser.sh /usr/local/lib/nanocrew/chromium
COPY --from=ports --chmod=644 /no_ports.so /usr/local/lib/nanocrew/no_ports.so

# With internet access, pip and npm install into the nano's own home folder.
ENV LANG=C.UTF-8 \
    NPM_CONFIG_PREFIX=/home/nano/.local \
    PIP_BREAK_SYSTEM_PACKAGES=1 \
    PIP_ROOT_USER_ACTION=ignore

# Chromium's own sandbox needs extra privileges that a nano's container never gets, so the container
# is the boundary. The browser runs as its own user and the nano's commands as another, so neither can
# touch the other's files or programs. It has a window, because many sites refuse one without. TigerVNC
# is its screen, so its owner can see and use it.
ENV AGENT_BROWSER_CONFIG=/etc/agent-browser.json \
    AGENT_BROWSER_EXECUTABLE_PATH=/usr/bin/chromium \
    AGENT_BROWSER_HEADED=1 \
    AGENT_BROWSER_ARGS=--no-sandbox,--disable-dev-shm-usage \
    AGENT_BROWSER_IDLE_TIMEOUT_MS=600000 \
    AGENT_BROWSER_NO_WEBMCP=1 \
    AGENT_BROWSER_SCREENSHOT_FORMAT=jpeg \
    AGENT_BROWSER_SCREENSHOT_QUALITY=80
