use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use dashmap::DashMap;
use tracing::debug;

/// How a player is routed to their game server.
#[derive(Debug, Clone)]
pub enum PlayerRoute {
    /// Player is connected through a UDP proxy.
    Proxy {
        proxy_id: String,
        client_ip: String,
        client_port: u32,
    },
    /// Player connected directly to the game server (seen via heartbeat only).
    Direct,
}

/// A player known to the daemon — merged from proxy reports and game-server heartbeats.
#[derive(Debug, Clone)]
pub struct NetworkPlayer {
    pub steam_id_64: String,
    /// Authoritative server from the game server heartbeat.
    pub server_id: String,
    pub route: PlayerRoute,
    pub last_seen: Instant,
}

/// Thread-safe unified player registry, keyed by steam_id_64.
/// Automatic deduplication: one entry per player across all servers/proxies.
#[derive(Clone)]
pub struct PlayerRegistry {
    players: Arc<DashMap<String, NetworkPlayer>>,
}

impl PlayerRegistry {
    pub fn new() -> Self {
        Self {
            players: Arc::new(DashMap::new()),
        }
    }

    /// Called on every game-server heartbeat when player list changes.
    /// Upserts all players for the given server; sets route to Direct if they
    /// have no existing proxy route, and removes any players for this server
    /// that are no longer in the heartbeat list.
    pub fn update_from_heartbeat(&self, server_id: &str, steam_ids: &[String]) {
        let id_set: HashSet<&str> = steam_ids.iter().map(|s| s.as_str()).collect();

        // Remove players on this server that are no longer in the heartbeat.
        self.players.retain(|_, p| {
            if p.server_id == server_id {
                id_set.contains(p.steam_id_64.as_str())
            } else {
                true
            }
        });

        // Upsert players reported by this server.
        for steam_id in steam_ids {
            self.players
                .entry(steam_id.clone())
                .and_modify(|p| {
                    // Update server and timestamp; preserve existing proxy route.
                    p.server_id = server_id.to_string();
                    p.last_seen = Instant::now();
                })
                .or_insert_with(|| NetworkPlayer {
                    steam_id_64: steam_id.clone(),
                    server_id: server_id.to_string(),
                    route: PlayerRoute::Direct,
                    last_seen: Instant::now(),
                });
        }

        metrics::gauge!("network_players_total").set(self.players.len() as f64);
        debug!(
            "Player registry: server {} reported {} player(s), total={}",
            server_id,
            steam_ids.len(),
            self.players.len()
        );
    }

    /// Called when a proxy reports a client connect.
    /// Enriches the player entry with proxy route information.
    pub fn update_from_proxy_connect(
        &self,
        steam_id_64: &str,
        proxy_id: &str,
        client_ip: &str,
        client_port: u32,
        backend_server_id: &str,
    ) {
        self.players
            .entry(steam_id_64.to_string())
            .and_modify(|p| {
                p.route = PlayerRoute::Proxy {
                    proxy_id: proxy_id.to_string(),
                    client_ip: client_ip.to_string(),
                    client_port,
                };
                p.server_id = backend_server_id.to_string();
                p.last_seen = Instant::now();
            })
            .or_insert_with(|| NetworkPlayer {
                steam_id_64: steam_id_64.to_string(),
                server_id: backend_server_id.to_string(),
                route: PlayerRoute::Proxy {
                    proxy_id: proxy_id.to_string(),
                    client_ip: client_ip.to_string(),
                    client_port,
                },
                last_seen: Instant::now(),
            });

        metrics::gauge!("network_players_total").set(self.players.len() as f64);
    }

    /// Called when a proxy reports a client disconnect.
    /// Clears the proxy route (player may still be on game server directly).
    /// Does NOT remove the entry — the next heartbeat will remove them if absent.
    pub fn update_from_proxy_disconnect(&self, steam_id_64: &str) {
        if let Some(mut p) = self.players.get_mut(steam_id_64) {
            p.route = PlayerRoute::Direct;
        }
    }

    /// Remove players not seen for longer than `max_age`.
    /// Called periodically from the reaper tick.
    pub fn reap_stale(&self, max_age: std::time::Duration) {
        let before = self.players.len();
        self.players
            .retain(|_, p| p.last_seen.elapsed() < max_age);
        let removed = before - self.players.len();
        if removed > 0 {
            metrics::gauge!("network_players_total").set(self.players.len() as f64);
            debug!("Player registry: reaped {removed} stale player(s)");
        }
    }

    /// Return the set of all currently known SteamID64s.
    pub fn live_steam_ids(&self) -> std::collections::HashSet<String> {
        self.players.iter().map(|e| e.key().clone()).collect()
    }

    /// Snapshot for TUI display.
    pub fn list_all(&self) -> Vec<NetworkPlayer> {
        let mut players: Vec<NetworkPlayer> = self
            .players
            .iter()
            .map(|e| e.value().clone())
            .collect();
        players.sort_by(|a, b| a.server_id.cmp(&b.server_id).then(a.steam_id_64.cmp(&b.steam_id_64)));
        players
    }

}

impl Default for PlayerRegistry {
    fn default() -> Self {
        Self::new()
    }
}
