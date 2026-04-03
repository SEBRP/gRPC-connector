use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::RwLock;
use std::time::Instant;

use dashmap::DashMap;
use tokio::sync::mpsc;
use tracing::{info, warn};

use crate::proxy_proto;

/// Information about a single player connected through a proxy.
#[derive(Debug, Clone)]
pub struct ClientInfo {
    pub steam_id_64: String,
    pub client_ip: String,
    pub client_port: u32,
    pub backend_server_id: String,
}

/// A connected proxy instance.
pub struct ProxyEntry {
    pub session_id: String,
    pub proxy_id: String,
    pub event_tx: Option<mpsc::Sender<proxy_proto::ProxyEvent>>,
    pub connected_clients: Vec<ClientInfo>,
    pub registered_at: Instant,
}

/// Thread-safe registry of connected proxy instances.
#[derive(Clone)]
pub struct ProxyRegistry {
    proxies: Arc<DashMap<String, ProxyEntry>>,
    startup_ready: Arc<AtomicBool>,
    default_server: Arc<RwLock<String>>,
    offline_message: Arc<String>,
}

impl ProxyRegistry {
    pub fn new(default_server: String, offline_message: String) -> Self {
        Self {
            proxies: Arc::new(DashMap::new()),
            startup_ready: Arc::new(AtomicBool::new(false)),
            default_server: Arc::new(RwLock::new(default_server)),
            offline_message: Arc::new(offline_message),
        }
    }

    /// Mark the daemon as ready to serve proxy config (called after startup delay).
    pub fn set_startup_ready(&self) {
        self.startup_ready.store(true, Ordering::Release);
        info!("Proxy registry: startup delay elapsed, now serving full config to proxies");
    }

    pub fn is_startup_ready(&self) -> bool {
        self.startup_ready.load(Ordering::Acquire)
    }

    pub fn default_server(&self) -> String {
        self.default_server.read().unwrap().clone()
    }

    /// Update the default server and broadcast a `FullConfigUpdate` to all proxies.
    /// Returns `true` if the value actually changed.
    pub fn set_default_server(&self, new_default: String) -> bool {
        let mut guard = self.default_server.write().unwrap();
        if *guard == new_default {
            return false;
        }
        info!("Default server changed: {} → {}", *guard, new_default);
        *guard = new_default;
        true
    }

    pub fn offline_message(&self) -> &str {
        &self.offline_message
    }

    /// Register a proxy. The event sender starts as `None` and is set when
    /// the proxy calls `Subscribe`.
    pub fn register(
        &self,
        session_id: String,
        proxy_id: String,
    ) {
        info!("Proxy '{proxy_id}' registered (session {session_id})");
        self.proxies.insert(
            session_id.clone(),
            ProxyEntry {
                session_id,
                proxy_id,
                event_tx: None,
                connected_clients: Vec::new(),
                registered_at: Instant::now(),
            },
        );
        metrics::counter!("proxy_registrations_total").increment(1);
        metrics::gauge!("proxy_connections_active").set(self.proxies.len() as f64);
    }

    /// Remove a proxy (e.g. on stream drop).
    pub fn unregister(&self, session_id: &str) {
        if let Some((_, entry)) = self.proxies.remove(session_id) {
            info!("Proxy '{}' unregistered (session {})", entry.proxy_id, session_id);
            metrics::gauge!("proxy_connections_active").set(self.proxies.len() as f64);
        }
    }

    pub fn is_registered(&self, session_id: &str) -> bool {
        self.proxies.contains_key(session_id)
    }

    /// Set the event sender for a proxy session (called when Subscribe
    /// establishes the event stream). Returns `true` if the session was found.
    pub fn set_sender(
        &self,
        session_id: &str,
        event_tx: mpsc::Sender<proxy_proto::ProxyEvent>,
    ) -> bool {
        if let Some(mut entry) = self.proxies.get_mut(session_id) {
            entry.event_tx = Some(event_tx);
            true
        } else {
            false
        }
    }

    /// Store a client connect report from a proxy.
    pub fn report_client_connect(&self, session_id: &str, client: ClientInfo) {
        if let Some(mut entry) = self.proxies.get_mut(session_id) {
            entry.connected_clients.push(client);
            metrics::counter!("proxy_client_reports_total", "proxy_id" => entry.proxy_id.clone())
                .increment(1);
        }
    }

    /// Remove a client from a proxy's connected_clients list by SteamID.
    pub fn report_client_disconnect(&self, session_id: &str, steam_id_64: &str) {
        if let Some(mut entry) = self.proxies.get_mut(session_id) {
            let before = entry.connected_clients.len();
            entry.connected_clients.retain(|c| c.steam_id_64 != steam_id_64);
            let removed = before - entry.connected_clients.len();
            if removed > 0 {
                info!(
                    "Proxy '{}': client {} disconnected ({} remaining)",
                    entry.proxy_id, steam_id_64, entry.connected_clients.len()
                );
            }
        }
    }

    /// Find which proxy session holds a given SteamID.
    pub fn find_proxy_for_player(&self, steam_id_64: &str) -> Option<String> {
        for entry in self.proxies.iter() {
            if entry
                .connected_clients
                .iter()
                .any(|c| c.steam_id_64 == steam_id_64)
            {
                return Some(entry.session_id.clone());
            }
        }
        None
    }

    /// Push a ProxyEvent to a single proxy by session_id.
    pub fn send_to_proxy(&self, session_id: &str, event: proxy_proto::ProxyEvent) {
        if let Some(entry) = self.proxies.get(session_id) {
            if let Some(tx) = &entry.event_tx {
                if tx.try_send(event).is_err() {
                    warn!(
                        "Proxy '{}' event channel full or closed, dropping event",
                        entry.proxy_id
                    );
                }
            }
        }
    }

    /// Broadcast a ProxyEvent to all connected proxies that have a live sender.
    pub fn broadcast(&self, event: proxy_proto::ProxyEvent) {
        let event_type = proxy_event_type_label(&event);
        let mut sent = 0u64;
        for entry in self.proxies.iter() {
            if let Some(tx) = &entry.event_tx {
                if tx.try_send(event.clone()).is_ok() {
                    sent += 1;
                } else {
                    warn!(
                        "Proxy '{}' event channel full or closed, dropping event",
                        entry.proxy_id
                    );
                }
                metrics::counter!(
                    "proxy_events_pushed_total",
                    "event_type" => event_type.to_string(),
                    "proxy_id" => entry.proxy_id.clone(),
                )
                .increment(1);
            }
        }
        if sent > 0 {
            tracing::debug!("Broadcast {event_type} to {sent} proxy(ies)");
        }
    }

    /// Number of connected proxies.
    pub fn len(&self) -> usize {
        self.proxies.len()
    }

    /// List proxy entries for TUI display: (proxy_id, client_count, uptime).
    pub fn list_entries(&self) -> Vec<(String, usize, std::time::Duration)> {
        let now = std::time::Instant::now();
        self.proxies
            .iter()
            .map(|e| {
                (
                    e.proxy_id.clone(),
                    e.connected_clients.len(),
                    now.duration_since(e.registered_at),
                )
            })
            .collect()
    }

    /// List all connected clients across all proxies for TUI display.
    pub fn list_clients(&self) -> Vec<ClientInfo> {
        self.proxies
            .iter()
            .flat_map(|e| e.connected_clients.clone())
            .collect()
    }
}

fn proxy_event_type_label(event: &proxy_proto::ProxyEvent) -> &'static str {
    match &event.event {
        Some(proxy_proto::proxy_event::Event::ServerStatus(_)) => "server_status",
        Some(proxy_proto::proxy_event::Event::ServerConfig(_)) => "server_config",
        Some(proxy_proto::proxy_event::Event::RoutingRules(_)) => "routing_rules",
        Some(proxy_proto::proxy_event::Event::FullConfig(_)) => "full_config",
        Some(proxy_proto::proxy_event::Event::TransferCmd(_)) => "transfer_command",
        Some(proxy_proto::proxy_event::Event::ServerRemoved(_)) => "server_removed",
        None => "unknown",
    }
}
