# =============================================================================
#  MultiServer Daemon — Docker Image
#
#  Build context must be the WORKSPACE ROOT (contains proto/ and daemon/).
#  The CI workflow must also place server-proxy/proto/proxy.proto into
#  the build context so build.rs can find it (see connector release.yml).
#
#  Build manually (from the multi-server monorepo root):
#    docker build -f connector/daemon/Dockerfile \
#      --build-context proxy-proto=server-proxy/proto \
#      connector
#
#  Or use docker-compose (recommended):
#    cd daemon && docker compose up -d --build
# =============================================================================

# ─── Build stage ───
FROM rust:1.93-slim-bookworm AS builder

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
