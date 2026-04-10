# =============================================================================
#  MultiServer Daemon — Docker Image
#
#  Build context is the connector repo root (contains proto/, daemon/, and
#  server-proxy-proto/).  CI fetches proxy.proto from the server-proxy repo
#  into server-proxy-proto/ before building (see release.yml).
#
#  Build manually (from the connector repo root):
#    mkdir -p server-proxy-proto
#    cp <path-to-server-proxy>/proto/proxy.proto server-proxy-proto/
#    docker build -f daemon/Dockerfile .
#
#  Or use docker-compose (recommended):
#    cd daemon && docker compose up -d --build
# =============================================================================

# ─── Build stage ───
FROM rust:1.94.1-slim-bookworm AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config git ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build

# 1) Copy proto definitions (changes rarely)
COPY proto/ proto/
COPY server-proxy-proto/proxy.proto /server-proxy/proto/proxy.proto

# 2) Copy manifests + build script (changes rarely)
COPY daemon/Cargo.toml daemon/Cargo.lock* daemon/build.rs daemon/

# 3) Dummy source to pre-build dependencies (cached layer)
RUN mkdir daemon/src && echo "fn main() {}" > daemon/src/main.rs

WORKDIR /build/daemon

RUN --mount=type=secret,id=git_token \
    --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/build/daemon/target \
    echo "machine github.com login x-access-token password $(cat /run/secrets/git_token)" > ~/.netrc && \
    chmod 600 ~/.netrc && \
    CARGO_NET_GIT_FETCH_WITH_CLI=true cargo build --release && \
    rm ~/.netrc

# 4) Copy real source and rebuild (only this layer invalidates on code changes)
COPY daemon/src/ src/
RUN touch src/main.rs

RUN --mount=type=secret,id=git_token \
    --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/build/daemon/target \
    echo "machine github.com login x-access-token password $(cat /run/secrets/git_token)" > ~/.netrc && \
    chmod 600 ~/.netrc && \
    CARGO_NET_GIT_FETCH_WITH_CLI=true cargo build --release && \
    rm ~/.netrc && \
    cp target/release/sebrp_multiserver_daemon /tmp/daemon && \
    strip /tmp/daemon

# ─── Runtime stage ───
FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --no-create-home --shell /usr/sbin/nologin appuser

WORKDIR /app

# Compiled binary
COPY --from=builder /tmp/daemon /app/daemon

# Default config — override at runtime by mounting /app/config.toml
COPY daemon/config.toml /app/config.toml

# Logs + certs directories with correct ownership
RUN mkdir -p /var/grpc-daemon/logs /app/certs && chown -R appuser:appuser /var/grpc-daemon /app/certs

USER appuser

EXPOSE 50051
EXPOSE 50052
VOLUME ["/var/grpc-daemon/logs"]

ENTRYPOINT ["/app/daemon"]
CMD ["--config", "/app/config.toml"]
