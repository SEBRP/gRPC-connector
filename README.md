# Multi Server gRPC Connector & Fast Joining for Seamless Experiences

## TODO

- anzahl an bots (voice bots) auch an den daemon schicken damit die metrics das herausfinden können um so die wirkliche Slotbelegung auf einem Server anzeigen zu können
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
