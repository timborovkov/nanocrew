# A nano's computer with a web browser, a desktop and the tools it's likely to need. Without internet access it
# can't install any itself. Build it from the root of the repository:
#
#     docker build --tag nanocrew-desktop docker/computer

# Even the newest Node.js comes with an older npm.
FROM node:26-trixie-slim AS node
RUN npm install --global --no-fund --no-audit npm@12

FROM oven/bun:1-slim AS bun

FROM scratch AS agent-amd64
ADD --chmod=755 --checksum=sha256:02a8212b11c45807eea77cee4dd3cd394f5b7574106d3b7f9d289fc23b934603 \
    https://github.com/vercel-labs/agent-browser/releases/download/v0.45.1/agent-browser-linux-x64 /agent-browser

FROM scratch AS agent-arm64
ADD --chmod=755 --checksum=sha256:dfb777dc8730ed24ddbb9f832265307d3027c302660a04bd6c83f60fc7dc78c3 \
    https://github.com/vercel-labs/agent-browser/releases/download/v0.45.1/agent-browser-linux-arm64 /agent-browser

FROM agent-${TARGETARCH} AS agent

# Debian's own is too old for some of what GitHub does now.
FROM scratch AS gh-amd64
ADD --checksum=sha256:76a64c047e63e296c7dc193ec56918dd852b6da8f1dbeeab5e60eb1faed01b7f \
    https://github.com/cli/cli/releases/download/v2.108.0/gh_2.108.0_linux_amd64.deb /gh.deb

FROM scratch AS gh-arm64
ADD --checksum=sha256:dc79baf37de1cd59e48ea51176ab2e2f86822da14fc1f7aec7a9c5f6792843ac \
    https://github.com/cli/cli/releases/download/v2.108.0/gh_2.108.0_linux_arm64.deb /gh.deb

FROM gh-${TARGETARCH} AS gh

FROM scratch AS tailscale-amd64
ADD --checksum=sha256:c5913f5e0ffe507759df6bdc318c6668b808dd798dd48ccdb085403c3b702eb7 \
    https://pkgs.tailscale.com/stable/tailscale_1.106.6_amd64.tgz /tailscale.tgz

FROM scratch AS tailscale-arm64
ADD --checksum=sha256:76acc25127c51ea02241030e996e986144d8b9e1097140bba84bd37853ed0c28 \
    https://pkgs.tailscale.com/stable/tailscale_1.106.6_arm64.tgz /tailscale.tgz

FROM tailscale-${TARGETARCH} AS tailscale-archive

FROM debian:trixie-slim AS tailscale
COPY --from=tailscale-archive /tailscale.tgz /
RUN tar --extract --gzip --file /tailscale.tgz --strip-components 1 --no-same-owner --directory /usr/local/bin \
        --wildcards '*/tailscale' '*/tailscaled'

# As one archive of that commit, because GitHub sometimes sends busy networks something else for single files.
FROM scratch AS nvm-archive
ADD --checksum=sha256:d3dbb948b1bd2bef7311977300c28dcb2e3ea4449e8a34c0164af84832d0681c \
    https://github.com/nvm-sh/nvm/archive/2c3c81460220c3164d991cfcd68f130dc85e25e2.tar.gz /nvm.tar.gz

FROM debian:trixie-slim AS nvm
COPY --from=nvm-archive /nvm.tar.gz /
RUN mkdir /nvm && tar --extract --gzip --file /nvm.tar.gz --strip-components 1 --no-same-owner --directory /nvm \
        --wildcards '*/nvm.sh' '*/nvm-exec' '*/LICENSE.md'

# For PowerPoint files. Debian only has what it needs, not the library itself.
FROM scratch AS pptx
ADD --checksum=sha256:160838e0b8565a8b1f67947675886e9fea18aa5e795db7ae531606d68e785cba \
    https://files.pythonhosted.org/packages/d9/4f/00be2196329ebbff56ce564aa94efb0fbc828d00de250b1980de1a34ab49/python_pptx-1.0.2-py3-none-any.whl /

# Makes videos from web pages. Its lock file has the checksum of all it brings.
FROM node AS hyperframes
COPY hyperframes/package.json hyperframes/package-lock.json /hyperframes/
RUN cd /hyperframes && npm ci --ignore-scripts --no-audit --no-fund

FROM debian:trixie-slim AS ports
RUN apt-get update && apt-get install --yes --no-install-recommends gcc libc6-dev
COPY no_ports.c /
RUN gcc -O2 -Wall -Werror -shared -fPIC -o /no_ports.so /no_ports.c

# All but the desktop. Only the tests use it by itself, to see that the desktop gives the browser nothing new.
FROM debian:trixie-slim AS computer

# Lets Nanocrew see that this image has a browser.
LABEL nanocrew.browser="1"

RUN apt-get update \
    && apt-get install --yes --no-install-recommends \
        bzip2 ca-certificates chromium curl ffmpeg file fonts-crosextra-caladea \
        fonts-crosextra-carlito fonts-dejavu-core fonts-inter fonts-lato fonts-liberation fonts-noto-cjk \
        fonts-noto-color-emoji fonts-noto-core fonts-open-sans fonts-roboto-unhinted g++ \
        git jq less libatomic1 libssl-dev make matchbox-window-manager nano openssh-client patch pkg-config \
        poppler-utils procps python3 python3-bs4 \
        python3-docx python3-httpx python3-lxml python3-matplotlib python3-numpy python3-openpyxl \
        python3-pandas python3-pil python3-pip python3-pypdf python3-pytest python3-reportlab \
        python3-requests python3-typing-extensions python3-venv python3-xlrd python3-xlsxwriter \
        python3-yaml ripgrep rsync rustup sqlite3 tigervnc-standalone-server tree unzip wget xvfb \
        xz-utils zip \
    && rm -rf /var/lib/apt/lists/* \
    && ln -s python3 /usr/bin/python \
    && useradd --create-home --uid 1000 browser \
    && echo '{}' > /etc/agent-browser.json

COPY --chmod=644 fonts.conf /etc/fonts/local.conf
COPY --from=agent /agent-browser /usr/local/bin/agent-browser
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules/npm /usr/local/lib/node_modules/npm
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
    && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx

COPY --from=bun /usr/local/bin/bun /usr/local/bin/bun
RUN ln -s bun /usr/local/bin/bunx
COPY --from=nvm /nvm /usr/local/lib/nvm
COPY --chmod=755 nvm.sh /usr/local/bin/nvm
RUN --mount=from=gh,target=/tmp/gh dpkg --install /tmp/gh/gh.deb

COPY --from=pptx / /tmp/pptx
RUN pip install --break-system-packages --no-cache-dir --no-deps --no-index --root-user-action ignore /tmp/pptx/*.whl \
    && rm -r /tmp/pptx

# For videos. It would report what's done with it, look for updates and leave a program running otherwise.
COPY --from=hyperframes /hyperframes/node_modules /usr/local/lib/hyperframes/node_modules
RUN ln -s ../lib/hyperframes/node_modules/.bin/hyperframes /usr/local/bin/hyperframes \
    && install --directory /usr/local/share/nanocrew
COPY --chmod=644 videos.md /usr/local/share/nanocrew/videos.md
ENV DO_NOT_TRACK=1 \
    HYPERFRAMES_BROWSER_PATH=/usr/bin/chromium \
    HYPERFRAMES_NO_AUTO_INSTALL=1 \
    HYPERFRAMES_NO_TELEMETRY=1 \
    HYPERFRAMES_NO_UPDATE_CHECK=1 \
    HYPERFRAMES_NO_WARM_CHECK=1 \
    HYPERFRAMES_SKIP_SKILLS=1

# A nano's commands run as a user of their own, so they can't get to the browser or change what it uses.
# The label lets Nanocrew see that. Only root could change the files below, and nothing runs as root.
LABEL nanocrew.apart="1"
RUN useradd --create-home --uid 1001 --shell /bin/bash nano \
    && chmod 700 /home/browser /home/nano \
    && install --directory --mode 1777 /tmp/.X11-unix \
    && install --directory /usr/local/lib/nanocrew
COPY --chmod=644 pipe.py /usr/local/lib/nanocrew/pipe.py

# Only runs once someone connects it. It has a user of its own, so a nano can use the connection, but can't
# read its key or change what it lets in.
RUN useradd --create-home --uid 1003 --shell /usr/sbin/nologin tailscale \
    && chmod 700 /home/tailscale \
    && install --directory --owner tailscale --mode 755 /run/tailscale
COPY --from=tailscale /usr/local/bin/tailscaled /usr/local/lib/nanocrew/tailscaled
COPY --from=tailscale /usr/local/bin/tailscale /usr/local/bin/tailscale
COPY --chmod=755 on-tailnet.sh /usr/local/lib/nanocrew/on-tailnet
COPY --chmod=644 tailnet.conf /etc/ssh/ssh_config.d/nanocrew.conf

# Lets the commands of a run share a connection to a machine. Only the nano gets to the sockets for that.
RUN install --directory --owner nano --mode 700 /run/nanocrew-ssh
COPY --chmod=644 shared-ssh.conf /etc/ssh/ssh_config.d/nanocrew-shared.conf
COPY --chmod=755 may-share-ssh.sh /usr/local/lib/nanocrew/may-share-ssh
COPY --chmod=755 ssh.sh /usr/local/bin/ssh
RUN ln -s ssh /usr/local/bin/scp

COPY --chmod=755 browser.sh /usr/local/lib/nanocrew/chromium
COPY --from=ports --chmod=644 /no_ports.so /usr/local/lib/nanocrew/no_ports.so

# With internet access, all of these install into the nano's own home folder. That's a volume, so what this
# image puts there only reaches nanos whose computer is new. Rust itself comes from `rustup`, because it's
# larger than most of what's here, and projects often want a version of their own.
ENV LANG=C.UTF-8 \
    BUN_INSTALL=/home/nano/.local \
    CARGO_INSTALL_ROOT=/home/nano/.local \
    NPM_CONFIG_PREFIX=/home/nano/.local \
    NPM_CONFIG_UPDATE_NOTIFIER=false \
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
    AGENT_BROWSER_NO_VERSION_CHECK=1 \
    AGENT_BROWSER_NO_WEBMCP=1 \
    AGENT_BROWSER_SCREENSHOT_FORMAT=jpeg \
    AGENT_BROWSER_SCREENSHOT_QUALITY=80

FROM debian:trixie-slim AS network
RUN apt-get update && apt-get install --yes --no-install-recommends gcc libc6-dev
COPY no_network.c /
RUN gcc -O2 -Wall -Werror -shared -fPIC -o /no_network.so /no_network.c

FROM computer AS desktop

# A browser here would share the screen with everything a nano runs, so nothing on the desktop starts one.
#
# And the nano's browser starts nothing of the desktop: a document from a stranger would be open where the
# sign-ins are. So every program and every handler that's new here is only for the nano's own group, and so is
# what looks for a program that opens something (`xdg-open`). A link to a program leaves the page as it is.
RUN programs() { find / -xdev \( -path /proc -o -path /sys -o -path /tmp \) -prune -o -type f -perm /111 -print | sort; } \
    && programs > /tmp/before \
    && apt-get update \
    && apt-get install --yes --no-install-recommends \
        adwaita-icon-theme dbus-bin dbus-daemon dbus-session-bus-common \
        libreoffice-calc libreoffice-gtk3 libreoffice-impress libreoffice-writer librsvg2-common mousepad ristretto \
        thunar xfce4-panel xfce4-settings xfce4-terminal xfdesktop4 xfwm4 \
    && rm -rf /var/lib/apt/lists/* \
    && cd /usr/share/applications \
    && rm chromium.desktop python3*.desktop xfce4-mail-reader.desktop xfce4-web-browser.desktop thunar.desktop \
    && programs | comm -13 /tmp/before - > /tmp/new \
    && printf '%s\n' /usr/bin/xdg-* /usr/lib/libreoffice /usr/share/applications >> /tmp/new \
    && xargs --delimiter '\n' chgrp nano < /tmp/new \
    && xargs --delimiter '\n' chmod o-rwx < /tmp/new \
    && rm /tmp/before /tmp/new

# Its screen runs as a user of its own, so the programs on it can't end it or put another in its place.
# They get in with a secret in this folder, which that user leaves for them. The label says all this is here.
LABEL nanocrew.desktop="1"
RUN useradd --create-home --uid 1002 --groups nano screen \
    && chown screen:nano /home/screen \
    && chmod 710 /home/screen
COPY --from=network --chmod=644 /no_network.so /usr/local/lib/nanocrew/no_network.so
COPY --chown=root:nano --chmod=750 desktop/start.sh /usr/local/lib/nanocrew/desktop
COPY --chown=root:nano --chmod=750 desktop/link.py /usr/local/lib/nanocrew/link
COPY --chmod=644 desktop/files.desktop desktop/link.desktop /usr/share/applications/
COPY --chmod=644 desktop/office.xcd /usr/lib/libreoffice/share/registry/nanocrew.xcd
COPY desktop/etc /etc/xdg
# Office programs show no welcome to whoever has seen this version, or so they think...
RUN sed -i "s/VERSION/$(soffice --version | grep -oE '[0-9]+\.[0-9]+' | head -n 1)/" /usr/lib/libreoffice/share/registry/nanocrew.xcd \
    && update-desktop-database /usr/share/applications
