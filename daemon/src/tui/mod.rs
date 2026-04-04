mod app;
mod input;
mod render;

use multi_server_common::log_buffer::LogBuffer;
use crate::player_registry::PlayerRegistry;
use crate::proxy_registry::ProxyRegistry;
use crate::registry::Registry;
use crate::routing_store::RoutingStore;

/// Initialise the terminal, run the TUI event loop, then restore the terminal.
pub async fn run(
    registry: Registry,
    proxy_registry: ProxyRegistry,
    routing_store: RoutingStore,
    player_registry: PlayerRegistry,
    log_buffer: LogBuffer,
) -> anyhow::Result<()> {
    let terminal = ratatui::init();
    let result = input::run_app(terminal, registry, proxy_registry, routing_store, player_registry, log_buffer).await;
    ratatui::restore();
    result
}
