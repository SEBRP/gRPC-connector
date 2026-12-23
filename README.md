# gRPC-connector

> **AI usage:** All code in this project was written by hand. The commits that removed the private-token usage from CI/Docker builds and that cleaned up this README were made with AI assistance (Claude). Design docs and research notes for this project were created with AI.

gRPC-based connector between GMod game servers, the daemon, and the proxy. The daemon is the single source of truth for server config, health, routing rules, and player metadata.

## Structure

| Path | Description |
| --- | --- |
| [`connector/`](connector/) | GMod binary module (`sebrp_multiserver`) — Lua API, build targets: [connector/README.md](connector/README.md) |
| [`daemon/`](daemon/) | Standalone gRPC daemon — registry, routing, proxy service, TUI |
| [`gmod-addon/`](gmod-addon/) | Lua addon — connects the module, handles events, rejects direct connections |

## Related projects

- [multi-server-stack](https://github.com/SEBRP/multi-server-stack): guide for connecting all of the projects below, with an example compose file.
- [proxy](https://github.com/SEBRP/proxy): the UDP proxy that connects to this daemon. The daemon build needs its `proto/proxy.proto`.
- [multi-server-common](https://github.com/SEBRP/multi-server-common): shared library, fetched automatically by Cargo.
- [game-server](https://github.com/SEBRP/game-server): Docker stack for the backend servers that load the module and addon.
- [voice-relay](https://github.com/SEBRP/voice-relay): cross-server voice chat.

## License

[MITNC-1.0](LICENSE) (MIT with an exclusion for Anthropic and its affiliates, source-available).
