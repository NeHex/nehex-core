# syntax=docker/dockerfile:1.7

ARG DOCKERHUB_MIRROR=docker.io
ARG USE_CHINA_MIRRORS=true

FROM ${DOCKERHUB_MIRROR}/library/node:22-alpine AS frontend-builder
ARG USE_CHINA_MIRRORS
WORKDIR /app/app/nehex-admin

COPY app/nehex-admin/package.json app/nehex-admin/package-lock.json ./
RUN --mount=type=cache,target=/root/.npm \
    if [ "$USE_CHINA_MIRRORS" = true ]; then npm ci --registry=https://registry.npmmirror.com; \
    else npm ci --registry=https://registry.npmjs.org --replace-registry-host=always; fi

COPY app/nehex-admin ./
RUN npm run build

FROM ${DOCKERHUB_MIRROR}/library/rust:1-bookworm AS backend-builder
ARG USE_CHINA_MIRRORS
WORKDIR /app

RUN --mount=type=bind,source=.cargo/config.toml,target=/tmp/nehex-cargo.toml \
    if [ "$USE_CHINA_MIRRORS" = true ]; then cp /tmp/nehex-cargo.toml "$CARGO_HOME/config.toml"; fi

COPY backend-rust/Cargo.toml backend-rust/Cargo.lock ./backend-rust/
RUN mkdir -p /app/backend-rust/src
COPY backend-rust/src/main.rs ./backend-rust/src/main.rs

# Pre-fetch dependencies so source-only changes don't re-download crates.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cd backend-rust && cargo fetch --manifest-path Cargo.toml --locked

COPY backend-rust ./backend-rust
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/backend-rust/target \
    cd backend-rust && find src -type f -exec touch {} + && cargo build --release --locked && \
    cp /app/backend-rust/target/release/backend-rust /app/backend-rust-release

FROM ${DOCKERHUB_MIRROR}/library/debian:bookworm-slim AS runtime
ARG USE_CHINA_MIRRORS
ENV ADMIN_MANAGER_BUILD_ON_STARTUP=false
ENV APP_ENV=prod

RUN if [ "$USE_CHINA_MIRRORS" = true ]; then sed -i "s@deb.debian.org@mirrors.aliyun.com@g" /etc/apt/sources.list.d/debian.sources; fi && \
    apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates curl && \
    rm -rf /var/lib/apt/lists/*

RUN groupadd --gid 10001 nehex && useradd --uid 10001 --gid nehex --create-home nehex

WORKDIR /app

COPY --from=backend-builder /app/backend-rust-release ./backend-rust/backend-rust
COPY --from=frontend-builder /app/app/nehex-admin/dist ./app/nehex-admin/dist

RUN mkdir -p /app/storage /app/backups && chown -R nehex:nehex /app

USER nehex

EXPOSE 7878

CMD ["/bin/sh", "-c", "/app/backend-rust/backend-rust migrate && exec /app/backend-rust/backend-rust"]
