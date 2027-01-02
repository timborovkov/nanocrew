# Nanocrew itself. The last stage is for hosts like Railway, which build that one. It has no Docker
# inside, so nanos need a RAILWAY_SANDBOX_TOKEN there. compose.yaml uses the `docker` stage.

FROM oven/bun:1.5.0@sha256:01967713f1169462f5d7a800801b3371a1061262bb44b9425a9049cee5d8eed8 AS frontend
WORKDIR /app
COPY package.json bun.lock bunfig.toml ./
RUN bun install --frozen-lockfile --ignore-scripts
COPY . .
RUN bun run build

FROM rust:1.100-slim-trixie@sha256:ad7ede69a91f2774ba938f9beeb7971568f056854f269b7be7b27cfb4d72062e AS server
WORKDIR /app
RUN apt-get update && apt-get install --yes --no-install-recommends build-essential cmake pkg-config
# The dependencies first, in a layer of their own, so building it again after a change only compiles Nanocrew.
COPY Cargo.toml Cargo.lock ./
COPY .cargo .cargo
COPY vendor vendor
RUN mkdir src && touch src/lib.rs && echo 'fn main() {}' > src/main.rs && cargo build --release --locked
COPY . .
# Cargo goes by when a file changed, and these can be older than the empty ones.
RUN touch src/lib.rs src/main.rs && cargo build --release --locked

# SearXNG, for the search that works from the start. It's a program of its own under the AGPL, unchanged
# but for its settings, so its licence and where it's from stay with it. docker/search/update.sh changes
# its version.
# It would ask git for its version, which isn't there, so the version is written down.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS search
RUN apt-get update && apt-get install --yes --no-install-recommends python3 python3-venv
ADD https://github.com/searxng/searxng.git#34c191342322802232b0769e07c3bf5c48e22a93 /source
COPY docker/search/requirements.txt /
RUN mkdir /opt/searxng \
    && cd /opt/searxng \
    && cp --recursive /source/searx /source/LICENSE /source/AUTHORS.rst . \
    && echo "https://github.com/searxng/searxng/tree/34c191342322802232b0769e07c3bf5c48e22a93" > SOURCE \
    && printf '%s = "2026.12.26+34c191342"\n' VERSION_STRING VERSION_TAG DOCKER_TAG > searx/version_frozen.py \
    && printf 'GIT_URL = "https://github.com/searxng/searxng"\nGIT_BRANCH = "master"\n' >> searx/version_frozen.py \
    && python3 -m venv .venv \
    && .venv/bin/pip install --no-cache-dir --require-hashes --only-binary :all: --requirement /requirements.txt \
    && .venv/bin/pip uninstall --yes pip \
    && python3 -m compileall -q searx
COPY docker/search/settings.yml docker/search/serve.sh /opt/searxng/

# What writes down speech in English, and tells other languages apart. People add those in Settings. The
# address has the version, which is the one in src/services/voice/here/languages.rs.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS speech
WORKDIR /speech
ADD --checksum=sha256:5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53 https://huggingface.co/TelegramMessenger/TinyASR/resolve/688bb321efd4609a4ff1378647faba0a6ce4e48e/models/en-ru-uk.tzf.gz ./
ADD --checksum=sha256:40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876 https://huggingface.co/TelegramMessenger/TinyASR/resolve/688bb321efd4609a4ff1378647faba0a6ce4e48e/models/tinylid.bin.gz ./
ADD --checksum=sha256:4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13 https://huggingface.co/TelegramMessenger/TinyASR/resolve/688bb321efd4609a4ff1378647faba0a6ce4e48e/models/silero_vad.onnx.gz ./
ADD --checksum=sha256:cc84c450dd4e4fd84932e09f1e4154cced22ce2026a2e949d26ceeca072a4d50 https://huggingface.co/TelegramMessenger/TinyASR/resolve/688bb321efd4609a4ff1378647faba0a6ce4e48e/models/tinypar.tpar.gz ./
COPY vendor/tinyasr/LICENSE ./
RUN gunzip *.gz && chmod 644 *

# All but Nanocrew itself, so docker/search/test.sh can try the search without compiling it.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS runtime
WORKDIR /app
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates python3 \
    && rm -rf /var/lib/apt/lists/*
RUN useradd --system nanocrew && useradd --system searxng
COPY --from=search /opt/searxng /opt/searxng
COPY docker/start.sh ./

ENV APP_NAME=Nanocrew \
    APP_ENV=production \
    APP_DEBUG=false \
    LOG_CHANNEL=stderr \
    DB_CONNECTION=sqlite \
    SESSION_DRIVER=database \
    CACHE_STORE=database \
    SERVER_HOST=0.0.0.0 \
    BUILT_IN_SEARCH=/run/search/wanted

# The database, uploads and APP_KEY are in /app/storage, so mount a volume there. It starts out empty.
CMD ["./start.sh"]

FROM runtime AS app
COPY --from=server /app/target/release/nanocrew ./
COPY --from=server /app/resources/views ./resources/views
COPY --from=frontend /app/public ./public
COPY --from=speech /speech ./speech
ENV SPEECH_MODELS=/app/speech
# Says what in here is by others, and under which licence.
COPY NOTICE LICENSE ./

# For a machine with Docker. compose.yaml hands in that machine's socket.
FROM app AS docker
COPY --from=docker:29-cli@sha256:cc8dfc3346c62e18fef4a763004e6a4a09edbe23c2796b5a531bc416fea27439 /usr/local/bin/docker /usr/local/bin/
# So `docker compose exec nanocrew nanocrew backup` works.
RUN ln -s /app/start.sh /usr/local/bin/nanocrew
# Without this it looks in root's home, which it may not open.
ENV DOCKER_CONFIG=/app/.docker
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s --start-interval=2s \
    CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/${PORT:-8000} && printf 'GET /up HTTP/1.0\\r\\n\\r\\n' >&3 && read -r _ status _ <&3 && [ \"$status\" = 200 ]"]

FROM app
