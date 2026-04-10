//! SteamID64 → real client IP mapping.
//!
//! Populated by `__MultiServer_ClientRealIP` events from the daemon,
//! queried from Lua via `MultiServer.GetPlayerRealIP(steam_id_64)`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

static MAP: LazyLock<Mutex<HashMap<String, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Store a SteamID64 → IP:Port mapping.
pub fn set(steam_id_64: &str, ip: &str) {
    MAP.lock().unwrap().insert(steam_id_64.to_string(), ip.to_string());
}

/// Look up the real IP:Port for a SteamID64.  Returns `None` if unknown.
pub fn get(steam_id_64: &str) -> Option<String> {
    MAP.lock().unwrap().get(steam_id_64).cloned()
}
