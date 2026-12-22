# A nano's computer with the tools it's likely to need. Without internet access it can't install any
# itself. Build it from the root of the repository:
#
#     docker build --tag nanocrew-computer docker/computer

FROM node:24-trixie-slim AS node

FROM debian:trixie-slim

RUN apt-get update \
    && apt-get install --yes --no-install-recommends \
        bzip2 ca-certificates curl file fonts-dejavu-core git jq less libatomic1 make openssh-client \
        patch poppler-utils procps python3 python3-bs4 python3-docx python3-httpx python3-lxml \
        python3-matplotlib python3-numpy python3-openpyxl python3-pandas python3-pil python3-pip \
        python3-pypdf python3-pytest python3-reportlab python3-requests python3-venv \
        python3-yaml ripgrep rsync sqlite3 tree unzip wget xz-utils zip \
    && rm -rf /var/lib/apt/lists/*

COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules/npm /usr/local/lib/node_modules/npm
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
    && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx

# The whole container is the nano's own, so pip may install into it when there is internet access.
ENV LANG=C.UTF-8 \
    PIP_BREAK_SYSTEM_PACKAGES=1 \
    PIP_ROOT_USER_ACTION=ignore
