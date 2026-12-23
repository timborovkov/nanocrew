# Nanocrew itself. The last stage is for hosts like Railway, which build that one. It has no Docker
# inside, so nanos need a RAILWAY_SANDBOX_TOKEN there. compose.yaml uses the `docker` stage.

FROM oven/bun:1.5.0@sha256:01967713f1169462f5d7a800801b3371a1061262bb44b9425a9049cee5d8eed8 AS frontend
WORKDIR /app
COPY package.json bun.lock bunfig.toml ./
RUN bun install --frozen-lockfile --ignore-scripts
COPY . .
RUN bun run build

FROM rust:1.99-slim-trixie@sha256:f6c4a35d21dbb3c89d7a8d056c193e94fc09037f2b58dd858b09c39a47dd02d7 AS server
WORKDIR /app
RUN apt-get update && apt-get install --yes --no-install-recommends build-essential cmake pkg-config
COPY . .
RUN cargo build --release --locked

FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS app
WORKDIR /app
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
RUN useradd --system nanocrew
COPY --from=server /app/target/release/nanocrew ./
COPY --from=server /app/resources/views ./resources/views
COPY --from=frontend /app/public ./public
COPY docker/start.sh ./

ENV APP_NAME=Nanocrew \
    APP_ENV=production \
    APP_DEBUG=false \
    LOG_CHANNEL=stderr \
    DB_CONNECTION=sqlite \
    SESSION_DRIVER=database \
    CACHE_STORE=database \
    QUEUE_CONNECTION=database \
    SERVER_HOST=0.0.0.0

# The database, uploads and APP_KEY are in /app/storage, so mount a volume there. It starts out empty.
CMD ["./start.sh"]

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
