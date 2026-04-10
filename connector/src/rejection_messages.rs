//! Rejection messages shown to players who connect directly to a backend
//! game server (e.g. via the `CheckPassword` Lua hook) instead of going
//! through a proxy.
//!
//! Templates live here (not in config / not networked) so operators can tweak
//! the wording per-deployment by editing this single file. Each template
//! supports `{placeholder}` tokens that are filled at runtime.
//!
//! Supported placeholders:
//!   {proxies}  — newline-separated list of online proxy ip:ports
//!
//! If the proxy list is empty, the `*_NO_PROXIES` fallback is used instead.

use crate::runtime::ProxyEntry;

/// Shown when a player tries to connect directly with the wrong password
/// and at least one proxy is online.
pub const DIRECT_CONNECT: &str = "\
Direct connections are not allowed on this server.\n\
Please connect through one of our proxies:\n\
{proxies}";

/// Shown when no proxies are online (e.g. during maintenance).
pub const DIRECT_CONNECT_NO_PROXIES: &str =
    "Direct connections are not allowed. Please try again later.";

/// Render the "direct connect rejected" message using the given proxy list.
pub fn render_direct_connect(proxies: &[ProxyEntry]) -> String {
    if proxies.is_empty() {
        DIRECT_CONNECT_NO_PROXIES.to_string()
    } else {
        let joined = proxies
            .iter()
            .map(|p| p.address.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        DIRECT_CONNECT.replace("{proxies}", &joined)
    }
}
