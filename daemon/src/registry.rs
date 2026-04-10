use dashmap::DashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tokio::sync::broadcast;
use tracing::info;

use crate::player_registry::PlayerRegistry;
use crate::proto;
use crate::proxy_registry::ProxyRegistry;
use crate::proxy_service;
use crate::routing_store::RoutingStore;

#[derive(Debug, Clone)]
pub struct ConnectedServer {
    pub server_id: String,
    pub session_id: String,
    pub server_address: String,
    pub hostname: String,
    pub map: String,
    pub gamemode: String,
    pub player_count: i32,
    pub max_players: i32,
    pub bot_count: i32,
    pub password: String,
    pub last_heartbeat: Instant,
    pub player_steam_ids: Vec<String>,
}

impl ConnectedServer {
    pub fn to_proto(&self) -> proto::ServerInfo {
        proto::ServerInfo {
            server_id: self.server_id.clone(),
            server_address: self.server_address.clone(),
            hostname: self.hostname.clone(),
            map: self.map.clone(),
            gamemode: self.gamemode.clone(),
            player_count: self.player_count,
            max_players: self.max_players,
            bot_count: self.bot_count,
            password: self.password.clone(),
        }
    }

    /// Update fields from heartbeat info. Returns flags indicating what changed.
    pub fn update_from_info(
        &mut self,
        info: &proto::ServerInfo,
        steam_ids: Vec<String>,
        players_updated: bool,
    ) -> HeartbeatDelta {
        let counts_changed = self.player_count != info.player_count
            || self.max_players != info.max_players
            || self.bot_count != info.bot_count;
        let password_changed = self.password != info.password;

        self.server_address = info.server_address.clone();
        self.hostname = info.hostname.clone();
        self.map = info.map.clone();
        self.gamemode = info.gamemode.clone();
        self.player_count = info.player_count;
        self.max_players = info.max_players;
        self.bot_count = info.bot_count;
        self.password = info.password.clone();
        self.last_heartbeat = Instant::now();
        if players_updated {
            self.player_steam_ids = steam_ids;
        }

        HeartbeatDelta {
            counts_changed,
            password_changed,
        }
    }
}

/// Flags indicating what changed in a heartbeat update.
pub struct HeartbeatDelta {
    pub counts_changed: bool,
    pub password_changed: bool,
}

#[derive(Clone)]
pub struct Registry {
    servers: Arc<DashMap<String, ConnectedServer>>,
    event_tx: broadcast::Sender<proto::ServerEvent>,
    players_dirty: Arc<AtomicBool>,
    proxy_registry: Arc<std::sync::Mutex<Option<ProxyRegistry>>>,
    routing_store: Arc<std::sync::Mutex<Option<RoutingStore>>>,
    player_registry: Arc<std::sync::Mutex<Option<PlayerRegistry>>>,
}

impl Registry {
    pub fn new(broadcast_capacity: usize) -> Self {
        let (event_tx, _) = broadcast::channel(broadcast_capacity);
        Self {
            servers: Arc::new(DashMap::new()),
            event_tx,
            players_dirty: Arc::new(AtomicBool::new(false)),
            proxy_registry: Arc::new(std::sync::Mutex::new(None)),
            routing_store: Arc::new(std::sync::Mutex::new(None)),
            player_registry: Arc::new(std::sync::Mutex::new(None)),
        }
    }

    /// Attach the proxy registry so game-server mutations can push events to proxies.
    pub fn set_proxy_registry(&self, pr: ProxyRegistry) {
        *self.proxy_registry.lock().unwrap() = Some(pr);
    }

    /// Attach the routing store so full-config broadcasts include routing rules.
    pub fn set_routing_store(&self, rs: RoutingStore) {
        *self.routing_store.lock().unwrap() = Some(rs);
    }

    /// Attach the player registry so heartbeats update the unified player view.
    pub fn set_player_registry(&self, pr: PlayerRegistry) {
        *self.player_registry.lock().unwrap() = Some(pr);
    }

    fn with_proxy_registry(&self, f: impl FnOnce(&ProxyRegistry)) {
        if let Some(ref pr) = *self.proxy_registry.lock().unwrap() {
            f(pr);
        }
    }

    fn with_proxy_and_routing(&self, f: impl FnOnce(&ProxyRegistry, &RoutingStore)) {
        let pr_guard = self.proxy_registry.lock().unwrap();
        let rs_guard = self.routing_store.lock().unwrap();
        if let (Some(pr), Some(rs)) = (&*pr_guard, &*rs_guard) {
            f(pr, rs);
        }
    }

    pub fn register(&self, session_id: String, server_id: String, info: &proto::ServerInfo) -> String {
        let entry = ConnectedServer {
            server_id: server_id.clone(),
            session_id: session_id.clone(),
            server_address: info.server_address.clone(),
            hostname: info.hostname.clone(),
            map: info.map.clone(),
            gamemode: info.gamemode.clone(),
            player_count: info.player_count,
            max_players: info.max_players,
            bot_count: info.bot_count,
            password: info.password.clone(),
            last_heartbeat: Instant::now(),
            player_steam_ids: Vec::new(),
        };
        self.servers.insert(session_id.clone(), entry);
        metrics::counter!("grpc_registrations_total").increment(1);
        metrics::gauge!("grpc_servers_connected").set(self.servers.len() as f64);

        self.notify_proxies_full_config();

        session_id
    }

    pub fn unregister(&self, session_id: &str) -> bool {
        let removed = self.servers.remove(session_id);
        if let Some((_, server)) = removed {
            metrics::counter!("grpc_unregistrations_total").increment(1);
            metrics::gauge!("grpc_servers_connected").set(self.servers.len() as f64);

            self.with_proxy_registry(|pr| {
                proxy_service::broadcast_server_removed(pr, &server.server_id);
            });
            self.notify_proxies_full_config();
            self.broadcast_server_list_update(&server.server_id);
            true
        } else {
            false
        }
    }

    pub fn is_registered(&self, session_id: &str) -> bool {
        self.servers.contains_key(session_id)
    }

    pub fn server_id_for_session(&self, session_id: &str) -> Option<String> {
        self.servers.get(session_id).map(|e| e.server_id.clone())
    }

    pub fn heartbeat(
        &self,
        session_id: &str,
        info: &proto::ServerInfo,
        steam_ids: Vec<String>,
        players_updated: bool,
    ) -> bool {
        if let Some(mut entry) = self.servers.get_mut(session_id) {
            let delta = entry.update_from_info(info, steam_ids, players_updated);
            if players_updated {
                self.players_dirty.store(true, Ordering::Relaxed);
                if let Some(ref pr) = *self.player_registry.lock().unwrap() {
                    pr.update_from_heartbeat(&info.server_id, &entry.player_steam_ids);
                }
            }
            metrics::counter!("grpc_heartbeats_total").increment(1);
            metrics::gauge!("grpc_players_per_server", "server_id" => info.server_id.clone())
                .set(info.player_count as f64);
            metrics::gauge!("grpc_bots_per_server", "server_id" => info.server_id.clone())
                .set(info.bot_count as f64);
            metrics::gauge!("grpc_server_info",
                "server_id" => info.server_id.clone(),
                "map" => info.map.clone(),
                "gamemode" => info.gamemode.clone(),
            ).set(1.0);

            if delta.counts_changed {
                let snapshot = entry.clone();
                self.with_proxy_registry(|pr| {
                    proxy_service::broadcast_server_status(pr, &snapshot);
                });
            }
            if delta.password_changed {
                let snapshot = entry.clone();
                self.with_proxy_registry(|pr| {
                    proxy_service::broadcast_server_config(pr, &snapshot);
                });
            }

            true
        } else {
            false
        }
    }

    pub fn get_network_players(&self) -> Vec<proto::NetworkPlayersEntry> {
        self.servers
            .iter()
            .map(|e| proto::NetworkPlayersEntry {
                server_id: e.value().server_id.clone(),
                steam_ids: e.value().player_steam_ids.clone(),
            })
            .collect()
    }

    pub fn list_servers(&self) -> Vec<proto::ServerInfo> {
        self.servers
            .iter()
            .map(|entry| entry.value().to_proto())
            .collect()
    }

    pub fn list_servers_full(&self) -> Vec<ConnectedServer> {
        self.servers
            .iter()
            .map(|entry| entry.value().clone())
            .collect()
    }

    pub fn label_for_session(&self, session_id: &str) -> String {
        self.servers
            .get(session_id)
            .map(|s| format!("{} ({})", s.hostname, s.server_address))
            .unwrap_or_else(|| format!("session:{}", session_id))
    }

    pub fn broadcast_event(&self, sender_session_id: &str, hook_name: String, args_json: String) -> usize {
        let source_server_id = self
            .servers
            .get(sender_session_id)
            .map(|e| e.server_id.clone())
            .unwrap_or_default();

        let event = proto::ServerEvent {
            source_server_id,
            hook_name,
            args_json,
        };
        let count = self.event_tx.send(event).unwrap_or(0);
        metrics::counter!("grpc_events_broadcast_total").increment(1);
        metrics::gauge!("grpc_event_receivers").set(count as f64);
        count
    }

    pub fn make_network_players_event(&self) -> proto::ServerEvent {
        #[derive(serde::Serialize)]
        struct Entry {
            server_id: String,
            steam_ids: Vec<String>,
        }

        let entries: Vec<Entry> = self
            .servers
            .iter()
            .map(|e| Entry {
                server_id: e.value().server_id.clone(),
                steam_ids: e.value().player_steam_ids.clone(),
            })
            .collect();

        let args_json = serde_json::to_string(&entries).unwrap_or_else(|_| "[]".into());
        proto::ServerEvent {
            source_server_id: "daemon".into(),
            hook_name: "__MultiServer_NetworkPlayers".into(),
            args_json,
        }
    }

    pub fn broadcast_network_players(&self) {
        if !self.players_dirty.swap(false, Ordering::Relaxed) {
            return;
        }
        let event = self.make_network_players_event();
        let total: usize = self
            .servers
            .iter()
            .map(|e| e.value().player_steam_ids.len())
            .sum();
        let server_count = self.servers.len();
        metrics::gauge!("grpc_total_players").set(total as f64);
        info!("Network players: {} across {} server(s)", total, server_count);
        let _ = self.event_tx.send(event);
    }

    pub fn make_server_list_event(&self, triggering_server_id: &str) -> proto::ServerEvent {
        #[derive(serde::Serialize)]
        struct Entry {
            server_id: String,
            server_address: String,
            hostname: String,
            map: String,
            gamemode: String,
            player_count: i32,
            max_players: i32,
        }

        let entries: Vec<Entry> = self
            .servers
            .iter()
            .map(|e| {
                let s = e.value();
                Entry {
                    server_id: s.server_id.clone(),
                    server_address: s.server_address.clone(),
                    hostname: s.hostname.clone(),
                    map: s.map.clone(),
                    gamemode: s.gamemode.clone(),
                    player_count: s.player_count,
                    max_players: s.max_players,
                }
            })
            .collect();

        let args_json = serde_json::to_string(&entries).unwrap_or_else(|_| "[]".into());
        proto::ServerEvent {
            source_server_id: triggering_server_id.to_string(),
            hook_name: "__MultiServer_ServerListUpdate".into(),
            args_json,
        }
    }

    pub fn broadcast_server_list_update(&self, triggering_server_id: &str) {
        let event = self.make_server_list_event(triggering_server_id);
        let _ = self.event_tx.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<proto::ServerEvent> {
        self.event_tx.subscribe()
    }

    pub fn reap_stale(&self, timeout: std::time::Duration) -> Vec<ConnectedServer> {
        let now = Instant::now();
        let stale: Vec<ConnectedServer> = self
            .servers
            .iter()
            .filter(|e| now.duration_since(e.value().last_heartbeat) > timeout)
            .map(|e| e.value().clone())
            .collect();

        for s in &stale {
            self.servers.remove(&s.session_id);
            self.with_proxy_registry(|pr| {
                proxy_service::broadcast_server_removed(pr, &s.server_id);
            });
        }
        if !stale.is_empty() {
            metrics::counter!("grpc_servers_reaped_total").increment(stale.len() as u64);
            metrics::gauge!("grpc_servers_connected").set(self.servers.len() as f64);
            self.notify_proxies_full_config();
            for s in &stale {
                self.broadcast_server_list_update(&s.server_id);
            }
        }
        stale
    }

    fn notify_proxies_full_config(&self) {
        self.with_proxy_and_routing(|pr, rs| {
            proxy_service::broadcast_full_config(pr, self, rs);
        });
    }
}
