# connector (binary module)

GMod binary module (`sebrp_multiserver`). Exposes the `MultiServer` Lua API and manages the gRPC connection to the daemon.

## Building

| Target | Command | Output file | Rename to |
| --- | --- | --- | --- |
| win32 | `cargo build --release --target i686-pc-windows-msvc` | `target/i686-pc-windows-msvc/release/gmsv_sebrp_multiserver.dll` | `gmsv_sebrp_multiserver_win32.dll` |
| win64 | `cargo build --release --target x86_64-pc-windows-msvc` | `target/x86_64-pc-windows-msvc/release/gmsv_sebrp_multiserver.dll` | `gmsv_sebrp_multiserver_win64.dll` |
| linux32 | `cargo build --release --target i686-unknown-linux-gnu` | `target/i686-unknown-linux-gnu/release/libgmsv_sebrp_multiserver.so` | `gmsv_sebrp_multiserver_linux.dll` |
| linux64 | `cargo build --release --target x86_64-unknown-linux-gnu` | `target/x86_64-unknown-linux-gnu/release/libgmsv_sebrp_multiserver.so` | `gmsv_sebrp_multiserver_linux64.dll` |

Rename the output file and place it in `garrysmod/lua/bin/`.

> Linux `.so` files are renamed to `.dll` — this is expected by Garry's Mod.

## Lua API

Full implementation: [src/lua_api.rs](src/lua_api.rs)

```lua
-- Connection
MultiServer.Connect(addr, server_id, tls)   -- tls: { ca_cert, cert, key, server_name }
MultiServer.Disconnect()

-- Events
MultiServer.SendEvent(hook_name, args_table) -- broadcast to all other servers
-- incoming: hook.Run(hook_name, source_server_id, ...args)

-- Players & servers
MultiServer.GetConnectedServers()            -- servers registered with the daemon
MultiServer.RequestNetworkPlayers()          -- request network-wide player list (async)
MultiServer.GetNetworkPlayers()              -- last received: { { server_id, steam_ids }, ... }
MultiServer.GetPlayerRealIP(sid64)           -- real client IP from proxy, or nil

-- Routing
MultiServer.TransferPlayer(sid64, target_server_id)
MultiServer.RequestRoutingRules()            -- async, result via MultiServer_RoutingRules hook
MultiServer.GetCachedRoutingRules()          -- last received rules as a table (synchronous)
MultiServer.SetRoutingRules(rules_table)     -- push full-replace rules to daemon

-- Proxy / direct-connect rejection
MultiServer.GetProxyList()                   -- { { proxy_id, address }, ... }
MultiServer.GetDirectConnectMessage()        -- rejection message with proxy addresses filled in

-- Misc
MultiServer.GetEnv(key)                      -- OS environment variable, or nil
```

## Hooks fired

```lua
hook.Add("MultiServer_TransferResult", _, function(accepted, error) end)
hook.Add("MultiServer_RoutingRules", _, function(rules) end)
```
