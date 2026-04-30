# Multi Server gRPC Connector

gRPC-based connector between game servers, the daemon, and the proxy. The daemon is the single source of truth for server config, health, routing rules, and player metadata.

## Lua API

```lua
MultiServer.TransferPlayer(steam_id_64, target_server_id)
MultiServer.GetRoutingRules()
MultiServer.SetRoutingRules(rules_table)
MultiServer.GetPlayerRealIP(steam_id_64)

-- Proxy-aware rejection helpers (use in CheckPassword)
MultiServer.GetProxyList()              -- table: { { proxy_id, address }, ... }
MultiServer.GetDirectConnectMessage()   -- string: rejection message with proxy addresses filled in
```

## Definition

- All gmod servers will always start with 128 slots
