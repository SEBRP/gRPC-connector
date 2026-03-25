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

# ─────────────────────────────────────────────────────────────────────────────
#  Stage 1 — Builder
# ─────────────────────────────────────────────────────────────────────────────
FROM rust:1.93-slim-bookworm AS builder

# protox is a pure-Rust protoc implementation, so no system protobuf tools
# are required.  pkg-config is needed in case any transitive dep links a C lib.
RUN apt-get update \
 && apt-get install -y --no-install-recommends pkg-config git ca-certificates \
 && rm -rf /var/lib/apt/lists/*

WORKDIR /build

# Copy the proto definitions that build.rs locates via ../proto/
COPY proto/ proto/

# Copy the daemon crate
COPY daemon/ daemon/

# Copy proxy.proto — build.rs expects it at ../../server-proxy/proto/proxy.proto
# relative to the daemon manifest dir (/build/daemon).  That resolves to
# /server-proxy/proto/proxy.proto, so we create that path here.
# The CI workflow copies this file into the build context before docker build.
COPY server-proxy-proto/proxy.proto /server-proxy/proto/proxy.proto

WORKDIR /build/daemon

# Set up git credentials and compile a release binary
RUN --mount=type=secret,id=git_token \
    echo "machine github.com login x-access-token password $(cat /run/secrets/git_token)" > ~/.netrc && \
    chmod 600 ~/.netrc && \
    CARGO_NET_GIT_FETCH_WITH_CLI=true cargo build --release && \
    rm ~/.netrc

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

# Change the permissions of the mounted logs directory to be writable by appuser
RUN mkdir -p /logs && chown appuser:appuser /logs

USER appuser

# gRPC ports (matches listen_addr in config.toml)
EXPOSE 50051
# Proxy gRPC port (matches proxy.listen_addr in config.toml)
EXPOSE 50052

ENTRYPOINT ["/app/daemon"]