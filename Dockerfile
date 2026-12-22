# Nanocrew itself, for hosts like Railway. It has no Docker inside, so it needs RAILWAY_SANDBOX_TOKEN,
# or a DOCKER_HOST and a `docker` command added to it.

FROM oven/bun:1.5.0 AS frontend
WORKDIR /app
COPY package.json bun.lock bunfig.toml ./
RUN bun install --frozen-lockfile --ignore-scripts
COPY . .
RUN bun run build

FROM rust:1.99-slim-trixie AS server
WORKDIR /app
RUN apt-get update && apt-get install --yes --no-install-recommends build-essential cmake pkg-config
COPY . .
RUN cargo build --release --locked

FROM debian:trixie-slim
WORKDIR /app
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
RUN useradd --system nanocrew
COPY --from=server /app/target/release/nanocrew ./
COPY --from=server /app/resources/views ./resources/views
COPY --from=frontend /app/public ./public

ENV APP_ENV=production \
    APP_DEBUG=false \
    LOG_CHANNEL=stderr \
    DB_CONNECTION=sqlite \
    SESSION_DRIVER=database \
    CACHE_STORE=database \
    QUEUE_CONNECTION=database \
    SERVER_HOST=0.0.0.0

# The database and uploads are in /app/storage, so mount a volume there. It starts out empty, and hosts
# like Railway give it to root, so only that part runs as root.
CMD ["sh", "-c", "mkdir -p storage/app storage/logs && chown -R nanocrew: storage && export SERVER_PORT=${PORT:-8000} && exec setpriv --reuid nanocrew --regid nanocrew --init-groups sh -c './nanocrew migrate --force && exec ./nanocrew serve'"]
