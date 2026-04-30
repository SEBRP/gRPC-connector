# grpc-daemon

Standalone gRPC daemon — single source of truth for server registry, routing rules, health, and player metadata. Listens on two separate ports: one for game servers, one for proxies.

## Usage

```bash
./grpc-daemon                        # config.toml in current directory
./grpc-daemon --config /path/to.toml
```

## config.toml

See the annotated example: [config.toml](config.toml)

## TLS (mTLS)

All connections are mutually authenticated. The daemon, game servers, and proxies all require certificates signed by a shared CA. Create the CA and issue server/client certs from it, then place them at the paths configured in `[tls]`.

## Terminal UI

Launches automatically when a TTY is detected, headless otherwise.

- **Dashboard** — connected servers, proxies, routing rules, player registry
- **Config** — live view of loaded config
- **Logs** — scrolling structured log

## File logging

All events written to `/var/grpc-daemon/logs/YYYY/MM/DD.log`.

## Building

```bash
cargo build --release
```
