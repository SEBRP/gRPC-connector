# Multi Server gRPC Connector & Fast Joining for Seamless Experiences

## TODO

- Refactor the VibeCoded connector & daemon
- clientseitiges grpc modul für administratoren / devs um direkt auf wichtige Sachen zuzugreifen ( unsere systeme so konfigurieren statt über das normale server backend? )
- Polish the template Code parts
- Crash on Map Change ? Debuggen
- GM Hostname Tool soll Netzwerk PlayerCount anzeigen
- Nur eine Verbindung pro iP:Port zulassen um lua refresh zu verhindern (mehrere verbindungen)

### FastDL

- Check FastDL possibilities (für einzelnen bestimmten content nutzen, sonst ws dl)
- Split files into parts for fastdl
- implement gluapack for Lua Files, serverweitig implementieren, billys Lizenz?

### Sprechfunk

- Sprechfunk Multiserver mit Modul ausprobieren
  - nextbot als Client über den Voice Packets gespielt werden
  - perhaps Networking direkt selbst machen statt Nextbot? + cl ui / hud
  - gmcl dll für client to client streaming
- addon für TS Integration anschauen ( steam workshop )
- [gm 8 Bit](https://github.com/Meachamp/gm_8bit/)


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

Aktueller Version Hash / Git Commit id sollte mitgesendet werden um zu sehen welcher Server auf welchem Stand ist für Update Planung (wann welcher Server neugestartet wird)

Option in Daemon um requests an bestimmte Server zu schicken (zb whitelists Temporãr) alles aus ratatui heraus

in verbindung: daemon kann server stoppen lassen damit diese neustarten (crashen oder gracefully)
