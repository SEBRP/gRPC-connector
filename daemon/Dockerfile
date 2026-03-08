# =============================================================================
#  MultiServer Daemon — Docker Image
#
#  Build context must be the WORKSPACE ROOT (contains proto/ and daemon/).
#
#  Build manually:
#    docker build -f daemon/Dockerfile -t multiserver-daemon:latest .
#
#  Or use docker-compose (recommended):
#    cd daemon && docker compose up -d --build
# =============================================================================

# ─────────────────────────────────────────────────────────────────────────────
#  Stage 1 — Builder
# ─────────────────────────────────────────────────────────────────────────────
FROM rust:1.93-slim-bookworm AS builder

# protox is a pure-Rust protoc implementation, so no system protobuf tools
# are required.  pkg-config is needed in case any transitive dep links a C lib.
RUN apt-get update \
 && apt-get install -y --no-install-recommends pkg-config openssh-client git \
 && rm -rf /var/lib/apt/lists/*

WORKDIR /build

# Copy the proto definitions that build.rs locates via ../proto/
COPY proto/ proto/

# Copy the daemon crate
COPY daemon/ daemon/

# Set up SSH for private repos
RUN --mount=type=secret,id=ssh_key \
    mkdir -p ~/.ssh && \
    ssh-keyscan -H github.com >> ~/.ssh/known_hosts && \
    cp /run/secrets/ssh_key ~/.ssh/id_rsa && \
    chmod 600 ~/.ssh/id_rsa && \
    git config --global url."git@github.com:".insteadOf "https://github.com/" && \
    git config --global url.ssh://git@github.com/.insteadOf https://github.com/

WORKDIR /build/daemon

# Compile a release binary
RUN --mount=type=secret,id=ssh_key \
    CARGO_NET_GIT_FETCH_WITH_CLI=true \
    cargo build --release

# ─────────────────────────────────────────────────────────────────────────────
#  Stage 2 — Runtime
# ─────────────────────────────────────────────────────────────────────────────
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/*

# Run as a non-root user
RUN useradd --system --no-create-home --shell /usr/sbin/nologin appuser

WORKDIR /app

# Compiled daemon binary
COPY --from=builder /build/daemon/target/release/sebrp_multiserver_daemon /app/daemon

# Default configuration — override at runtime by mounting /app/config.toml
# The default already points certs to /app/certs/ (relative to WORKDIR)
COPY daemon/config.toml /app/config.toml

# Placeholder certs directory — mount the real certs here at runtime
RUN mkdir -p /app/certs && chown appuser:appuser /app/certs

USER appuser

# gRPC port (matches listen_addr in config.toml)
EXPOSE 50051
# Prometheus metrics (HTTP)
EXPOSE 9100/tcp

ENTRYPOINT ["/app/daemon"]
