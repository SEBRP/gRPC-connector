use dashmap::DashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Instant;
use tokio::sync::broadcast;
use tracing::info;

use crate::proto;

/// Metadata about a connected game server.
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
    pub last_heartbeat: Instant,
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
        }
    }

    /// Update fields from a heartbeat.
    pub fn update_from_info(&mut self, info: &proto::ServerInfo) {
        self.server_address = info.server_address.clone();
        self.hostname = info.hostname.clone();
        self.map = info.map.clone();
        self.gamemode = info.gamemode.clone();
        self.player_count = info.player_count;
        self.max_players = info.max_players;
        self.last_heartbeat = Instant::now();
    }
}

/// Central registry of all connected game servers.
#[derive(Clone)]
pub struct Registry {
    /// session_id → ConnectedServer
    servers: Arc<DashMap<String, ConnectedServer>>,
    /// Broadcast channel for fan-out of events to subscribers
    event_tx: broadcast::Sender<proto::ServerEvent>,
    /// Last total player count that was broadcast (-1 = never broadcast)
    last_network_count: Arc<AtomicI32>,
}

impl Registry {
    pub fn new(broadcast_capacity: usize) -> Self {
        let (event_tx, _) = broadcast::channel(broadcast_capacity);
        Self {
            servers: Arc::new(DashMap::new()),
            event_tx,
            last_network_count: Arc::new(AtomicI32::new(-1)),
        }
    }

    /// Register a new server, returning the session_id.
    pub fn register(&self, session_id: String, server_id: String, info: &proto::ServerInfo) -> String {
        let entry = ConnectedServer {
            server_id,
            session_id: session_id.clone(),
            server_address: info.server_address.clone(),
            hostname: info.hostname.clone(),
            map: info.map.clone(),
            gamemode: info.gamemode.clone(),
            player_count: info.player_count,
            max_players: info.max_players,
            last_heartbeat: Instant::now(),
        };
        self.servers.insert(session_id.clone(), entry);
        session_id
    }

    /// Unregister a server by session_id.
    pub fn unregister(&self, session_id: &str) -> bool {
        self.servers.remove(session_id).is_some()
    }

    /// Check if a session_id is registered.
    pub fn is_registered(&self, session_id: &str) -> bool {
        self.servers.contains_key(session_id)
    }

    /// Return the server_id associated with a session, if any.
    pub fn server_id_for_session(&self, session_id: &str) -> Option<String> {
        self.servers.get(session_id).map(|e| e.server_id.clone())
    }

    /// Update a server's info from a heartbeat.
    pub fn heartbeat(&self, session_id: &str, info: &proto::ServerInfo) -> bool {
        if let Some(mut entry) = self.servers.get_mut(session_id) {
            entry.update_from_info(info);
            true
        } else {
            false
        }
    }

    /// List all currently connected servers as proto messages.
    pub fn list_servers(&self) -> Vec<proto::ServerInfo> {
        self.servers
            .iter()
            .map(|entry| entry.value().to_proto())
            .collect()
    }

    /// List all connected servers with full metadata (including `last_heartbeat`).
    pub fn list_servers_full(&self) -> Vec<ConnectedServer> {
        self.servers
            .iter()
            .map(|entry| entry.value().clone())
            .collect()
    }

    /// Return a human-readable label "hostname (server_address)" for a session.
    /// Falls back to "session:<id>" when the session is unknown.
    pub fn label_for_session(&self, session_id: &str) -> String {
        self.servers
            .get(session_id)
            .map(|s| format!("{} ({})", s.hostname, s.server_address))
            .unwrap_or_else(|| format!("session:{}", session_id))
    }

    /// Broadcast a hook event to all subscribers except the sender.
    /// Returns the number of receivers the message was sent to.
    pub fn broadcast_event(&self, sender_session_id: &str, hook_name: String, args_json: String) -> usize {
        // Resolve the sender's server_id from their session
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
        self.event_tx.send(event).unwrap_or(0)
    }

    /// Sum the player counts of all connected servers and broadcast the total
    /// as a `__MultiServer_NetworkCount` internal event.
    ///
    /// The broadcast is skipped if fewer than 2 servers are connected, or if
    /// the total has not changed since the last time it was broadcast.
    pub fn broadcast_network_count(&self) {
        let server_count = self.servers.len();
        if server_count < 2 {
            return;
        }

        let total: i32 = self.servers.iter().map(|e| e.value().player_count).sum();
        let last = self.last_network_count.load(Ordering::Relaxed);
        if total == last {
            return;
        }

        info!("Global Players: {} ({} servers)", total, server_count);
        self.last_network_count.store(total, Ordering::Relaxed);
        let event = proto::ServerEvent {
            source_server_id: "daemon".into(),
            hook_name: "__MultiServer_NetworkCount".into(),
            args_json: total.to_string(),
        };
        let _ = self.event_tx.send(event);
    }

    /// Broadcast an updated server list to all subscribers.
    /// Called whenever a server connects or disconnects.
    pub fn broadcast_server_list_update(&self, triggering_server_id: &str) {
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
        let event = proto::ServerEvent {
            source_server_id: triggering_server_id.to_string(),
            hook_name: "__MultiServer_ServerListUpdate".into(),
            args_json,
        };
        let _ = self.event_tx.send(event);
    }

    /// Get a new broadcast receiver for subscribing to events.
    pub fn subscribe(&self) -> broadcast::Receiver<proto::ServerEvent> {
        self.event_tx.subscribe()
    }

    /// Remove servers whose heartbeat has timed out.
    /// Returns the full [`ConnectedServer`] entry for every removed server.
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
        }
        stale
    }
}
