//! Central store for SteamID-based routing rules.
//!
//! Game servers push rules via `SetRoutingRules` (full-replace semantics,
//! last writer wins).  The daemon broadcasts a `RoutingRulesUpdate` to all
//! proxies whenever the rule set changes.
//!
//! Rules with `ttl_seconds > 0` are automatically expired by a periodic
//! sweep task spawned via [`spawn_ttl_sweep`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use std::sync::RwLock;
use tracing::info;

/// A single routing rule with optional TTL.
#[derive(Debug, Clone)]
pub struct StoredRule {
    pub steam_id_64: String,
    pub target_server_id: String,
    pub priority: i32,
    /// `None` = permanent (no expiry).
    pub expires_at: Option<Instant>,
    pub ttl_seconds: i64,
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

    /// Full-replace: discard all existing rules and install `rules`.
    /// Returns the new rule count.
    pub fn replace_all(&self, rules: Vec<StoredRule>) -> usize {
        let count = rules.len();
        *self.inner.write().unwrap() = rules;
        metrics::gauge!("routing_rules_active").set(count as f64);
        count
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
