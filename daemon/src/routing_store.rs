//! Central store for SteamID-based routing rules.
//!
//! Two categories of rules coexist:
//!
//! - **Game-server rules** — pushed by game servers via `SetRoutingRules`
//!   (full-replace semantics, last writer wins).
//! - **Manual rules** — added/removed by the daemon operator through the TUI.
//!   Game-server `replace_all` calls never touch manual rules.
//!
//! Rules with `ttl_seconds > 0` are automatically expired by a periodic
//! sweep task spawned via [`spawn_ttl_sweep`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use std::sync::RwLock;
use tracing::info;

/// Where a rule originated from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleSource {
    /// Set by a game server via gRPC.
    GameServer,
    /// Added manually by the operator via the daemon TUI.
    Manual,
}

/// A single routing rule with optional TTL.
#[derive(Debug, Clone)]
pub struct StoredRule {
    pub steam_id_64: String,
    pub target_server_id: String,
    pub priority: i32,
    /// `None` = permanent (no expiry).
    pub expires_at: Option<Instant>,
    pub ttl_seconds: i64,
    pub source: RuleSource,
}

/// Thread-safe routing rule store.
#[derive(Debug, Clone)]
pub struct RoutingStore {
    inner: Arc<RwLock<Vec<StoredRule>>>,
}

impl RoutingStore {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(Vec::new())),
        }
    }

    /// Replace all **game-server** rules while preserving manual rules.
    /// Returns the total rule count after replacement.
    pub fn replace_all(&self, rules: Vec<StoredRule>) -> usize {
        let mut store = self.inner.write().unwrap();
        // Keep manual rules, drop all game-server rules.
        store.retain(|r| r.source == RuleSource::Manual);
        store.extend(rules);
        let count = store.len();
        metrics::gauge!("routing_rules_active").set(count as f64);
        count
    }

    /// Add or update a manual routing rule (upsert by steam_id_64).
    /// Returns the total rule count.
    pub fn upsert_manual(&self, rule: StoredRule) -> usize {
        let mut store = self.inner.write().unwrap();
        // Remove existing manual rule for the same SteamID.
        store.retain(|r| !(r.source == RuleSource::Manual && r.steam_id_64 == rule.steam_id_64));
        store.push(rule);
        let count = store.len();
        metrics::gauge!("routing_rules_active").set(count as f64);
        count
    }

    /// Remove a manual routing rule by steam_id_64.
    /// Returns `true` if a rule was removed.
    pub fn remove_manual(&self, steam_id_64: &str) -> bool {
        let mut store = self.inner.write().unwrap();
        let before = store.len();
        store.retain(|r| !(r.source == RuleSource::Manual && r.steam_id_64 == steam_id_64));
        let removed = before > store.len();
        if removed {
            metrics::gauge!("routing_rules_active").set(store.len() as f64);
        }
        removed
    }

    /// Read a snapshot of all (non-expired) rules.
    pub fn snapshot(&self) -> Vec<StoredRule> {
        let now = Instant::now();
        self.inner
            .read()
            .unwrap()
            .iter()
            .filter(|r| r.expires_at.map_or(true, |exp| exp > now))
            .cloned()
            .collect()
    }

    /// Read a snapshot of only manual (non-expired) rules.
    pub fn manual_snapshot(&self) -> Vec<StoredRule> {
        let now = Instant::now();
        self.inner
            .read()
            .unwrap()
            .iter()
            .filter(|r| {
                r.source == RuleSource::Manual
                    && r.expires_at.map_or(true, |exp| exp > now)
            })
            .cloned()
            .collect()
    }

    /// Remove expired rules.  Returns the number removed.
    pub fn sweep_expired(&self) -> usize {
        let now = Instant::now();
        let mut rules = self.inner.write().unwrap();
        let before = rules.len();
        rules.retain(|r| r.expires_at.map_or(true, |exp| exp > now));
        before - rules.len()
    }
}

impl Default for RoutingStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Convert TTL seconds to an `expires_at` instant.
pub fn ttl_to_expiry(ttl_seconds: i64) -> Option<Instant> {
    if ttl_seconds <= 0 {
        None
    } else {
        Some(Instant::now() + Duration::from_secs(ttl_seconds as u64))
    }
}

/// Spawn a background task that periodically removes expired rules.
/// When rules are removed, it calls `on_change` so the caller can
/// broadcast updates to proxies.
pub fn spawn_ttl_sweep<F>(store: RoutingStore, interval: Duration, on_change: F)
where
    F: Fn(&RoutingStore) + Send + 'static,
{
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(interval);
        loop {
            tick.tick().await;
            let removed = store.sweep_expired();
            if removed > 0 {
                info!("Routing store: swept {removed} expired rule(s)");
                metrics::counter!("routing_rules_expired_total").increment(removed as u64);
                on_change(&store);
            }
        }
    });
}
