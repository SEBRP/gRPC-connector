# gmod-addon

GMod addon for the MultiServer connector. Loads the `sebrp_multiserver` binary module, connects to the daemon, and handles cross-server events and direct-connect rejection.

## Installation

1. Place the `sebrp_multiserver` binary module in `garrysmod/lua/bin/` (see [connector/README.md](../connector/README.md) for build targets).
2. Drop this addon into `garrysmod/addons/` or copy the `lua/` tree into `garrysmod/lua/`.
3. Place the client TLS certificates in `garrysmod/`:
   - `multiserver_ca.crt`
   - `multiserver_client.crt`
   - `multiserver_client.key`

## Configuration

| Variable | Default | Description |
| --- | --- | --- |
| `MULTISERVER_DAEMON_ADDR` | `127.0.0.1:50051` | Daemon address |
| `MULTISERVER_SERVER_ID` | `main` | This server's unique ID |

Set these in your Docker Compose or server startup script.
