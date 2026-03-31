# Multi Server gRPC Connector

gRPC-based connector between game servers, the daemon, and the proxy. The daemon is the single source of truth for server config, health, routing rules, and player metadata.

## Open

- Gmod module should send player and nextbot (voice bot) counts separately so we can calculate free slots
- All gmod servers will always start with 128 slots
- Connector should forward transfer requests from players to the proxy
- Daemon should forward real IP info from proxy to game servers for `GetRealIPAddress`
- Module should read config from TOML file in the garrysmod folder instead of Lua code
- Modularize & cleanup daemon code
- Remove redundant raw-counter Grafana panels (voice relay dashboard: 5 stat panels, daemon dashboard: 3 bar charts)
- Fix Proxy Rating & not showing up in recently played on servers

## Later

- GM Hostname Tool should show network-wide player count
- Only allow one connection per IP:Port to prevent Lua refresh exploits

- Managment Addon (in GAS?)
  - Pilot kann Spieler zu anderem Server schicken, Spieler werden gewhitelistet für 15 min und cl gefragt zu wechseln
- Hook zum Checken ob Spieler joinen darf
  - (High) Teammitglied?
  - Spieler für Server freigeschaltet (hierhin geschickt?)
  - Max Player Cap in gesamten Netzwerk
  - ausführliche Deny Message mit connect zum Hub Server
- 1 Hub Server (Kamino)
  - Venator Server
  - Weitere Maps
  - Einheiten verteilt stationiert vllt
  - TMs sollen switchen können
- wichtige Addons müssen in Sync gehalten werden (GM, GAS, SAM, ... [ausarbeiten])
  - Logging Zentral in gleicher db oder per Server?
  - eigenes logging addon bzw rewrite mit extra db mit server zuordnung + globaler log suche / in tui?
- unwichtige Sachen wie bombs etc werden nur gleich konfiguriert
  - konfiguration für addons nur auf dev server erlauben? rest bekommt die settings festgelegt?