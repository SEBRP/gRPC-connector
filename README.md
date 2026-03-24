# Multi Server gRPC Connector & Fast Joining for Seamless Experiences

## TODO

- the gmod module should send the count of players and nextbots (voice bots) separately to the connector so we can calculate the free slots
- all gmod server will always start with 128 slots
- the connector is supposed to receive transfer requests from players to other servers connected to the daemon and forward these requests to the proxy
- the daemon should take the ip informations he receives from the proxy and forward it {to all gmod servers|to the one the player is currently on} so the module can save the real ip of an player in an separate GetRealIPAddress Method on the player object
- the module should read its configuration from an toml file in the garrysmod folder instead of lua code

## Later

- GM Hostname Tool soll Netzwerk PlayerCount anzeigen
- Nur eine Verbindung pro iP:Port zulassen um lua refresh zu verhindern (mehrere verbindungen)

## Multi Server Konzept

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
