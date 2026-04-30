# connector

gRPC-based connector between GMod game servers, the daemon, and the proxy. The daemon is the single source of truth for server config, health, routing rules, and player metadata.

## Structure

| Path | Description |
| --- | --- |
| [`connector/`](connector/) | GMod binary module (`sebrp_multiserver`) — Lua API, build targets: [connector/README.md](connector/README.md) |
| [`daemon/`](daemon/) | Standalone gRPC daemon — registry, routing, proxy service, TUI |
| [`gmod-addon/`](gmod-addon/) | Lua addon — connects the module, handles events, rejects direct connections |
