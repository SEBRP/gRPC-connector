mod auth;
mod config;
mod player_registry;
mod proxy_registry;
mod proxy_service;
mod registry;
mod routing_store;
mod server;
mod tui;

pub mod proto {
    tonic::include_proto!("multiserver");
}

pub mod proxy_proto {
    tonic::include_proto!("proxy");
}

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use tonic::transport::{Certificate, Identity, Server, ServerTlsConfig};
use tracing::{info, warn};
use tracing_subscriber::prelude::*;

use config::Config;
use multi_server_common::file_logger;
use multi_server_common::log_buffer::{LogBuffer, TuiLogLayer};
use player_registry::PlayerRegistry;
use proto::multi_server_service_server::MultiServerServiceServer;
use proxy_proto::proxy_service_server::ProxyServiceServer;
use proxy_registry::ProxyRegistry;
use proxy_service::ProxyServiceImpl;
use registry::Registry;
use routing_store::RoutingStore;
use server::MultiServerImpl;

#[tokio::main]
async fn main() -> Result<()> {
    let config_path = multi_server_common::config::resolve_config_path("config.toml");

    let log_buffer = LogBuffer::new();
    let config: Config = multi_server_common::config::load_config(&config_path)?;
    let log_dir = PathBuf::from(&config.logging.log_dir);
    let file_logger = file_logger::spawn_file_logger(log_dir, Some(log_buffer.clone()));

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .with(TuiLogLayer::new(log_buffer.clone()))
        .with(file_logger::FileLogLayer::new(file_logger))
        .init();

    let listen_addr = config.server.listen_addr.parse()?;
    let heartbeat_timeout = Duration::from_secs(config.health.heartbeat_timeout_secs);

    info!("Daemon Config Loaded");
    info!("Starting gRPC server on {listen_addr}");

    if let Some(ref bind) = config.server.metrics_bind {
        let addr: std::net::SocketAddr = bind.parse()?;
        metrics_exporter_prometheus::PrometheusBuilder::new()
            .with_http_listener(addr)
            .install()
            .expect("Failed to install Prometheus exporter");
        info!("Prometheus metrics on http://{addr}/metrics");
    }

    let registry = Registry::new(256);
    let proxy_registry = ProxyRegistry::new(
        config.proxy.default_server.clone(),
        config.proxy.offline_message.clone(),
    );
    registry.set_proxy_registry(proxy_registry.clone());

    let routing_store = RoutingStore::new();
    registry.set_routing_store(routing_store.clone());

    let player_registry = PlayerRegistry::new();
    registry.set_player_registry(player_registry.clone());

    // Periodic TTL sweep for routing rules — broadcast updates when rules expire.
    {
        let proxy_reg = proxy_registry.clone();
        routing_store::spawn_ttl_sweep(
            routing_store.clone(),
            Duration::from_secs(30),
            move |store| {
                let rules = store.snapshot();
                proxy_service::broadcast_routing_rules(&proxy_reg, &rules);
            },
        );
    }

    {
        let registry = registry.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(60));
            interval.tick().await;
            loop {
                interval.tick().await;
                registry.broadcast_network_players();
            }
        });
    }

    {
        let registry = registry.clone();
        let player_reg = player_registry.clone();
        let proxy_reg = proxy_registry.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(10));
            loop {
                interval.tick().await;
                let stale = registry.reap_stale(heartbeat_timeout);
                for server in &stale {
                    warn!(
                        "Reaped stale server {} ({}) [id: {}] — heartbeat timeout",
                        server.hostname, server.server_address, server.server_id
                    );
                }
                // Sweep players not seen for 2× heartbeat interval.
                player_reg.reap_stale(heartbeat_timeout * 2);
                // Purge stale proxy client entries whose SteamIDs are no longer
                // in the player registry (handles lost disconnect reports and
                // pre-handshake disconnects where steam_id was never known).
                proxy_reg.cleanup_stale_clients(&player_reg.live_steam_ids());
            }
        });
    }

    let tls_cert = std::fs::read(&config.tls.cert_path)
        .with_context(|| format!("reading TLS cert from {}", config.tls.cert_path))?;
    let tls_key = std::fs::read(&config.tls.key_path)
        .with_context(|| format!("reading TLS key from {}", config.tls.key_path))?;
    let client_ca = std::fs::read(&config.tls.client_ca_path)
        .with_context(|| format!("reading client CA cert from {}", config.tls.client_ca_path))?;

    let tls_config = ServerTlsConfig::new()
        .identity(Identity::from_pem(&tls_cert, &tls_key))
        .client_ca_root(Certificate::from_pem(&client_ca));

    info!(
        "TLS (mTLS) configured — cert: {}, client CA: {}",
        config.tls.cert_path, config.tls.client_ca_path
    );

    let service = MultiServerImpl {
        registry: registry.clone(),
        routing_store: routing_store.clone(),
        proxy_registry: proxy_registry.clone(),
    };

    let mut grpc_server = Server::builder().tls_config(tls_config.clone())?;
    tokio::spawn(async move {
        if let Err(e) = grpc_server
            .add_service(MultiServerServiceServer::new(service))
            .serve(listen_addr)
            .await
        {
            tracing::error!("gRPC server (game) crashed: {e}");
        }
    });

    // ── Proxy gRPC listener (separate port, same mTLS CA) ──
    let proxy_listen_addr = config.proxy.listen_addr.parse()?;
    info!("Starting proxy gRPC server on {proxy_listen_addr}");

    let proxy_service = ProxyServiceImpl {
        proxy_registry: proxy_registry.clone(),
        game_registry: registry.clone(),
        routing_store: routing_store.clone(),
        player_registry: player_registry.clone(),
    };

    let mut proxy_grpc_server = Server::builder().tls_config(tls_config)?;
    tokio::spawn(async move {
        if let Err(e) = proxy_grpc_server
            .add_service(ProxyServiceServer::new(proxy_service))
            .serve(proxy_listen_addr)
            .await
        {
            tracing::error!("gRPC server (proxy) crashed: {e}");
        }
    });

    // ── Startup delay — wait before sending full config to proxies ──
    {
        let proxy_registry = proxy_registry.clone();
        let delay_secs = config.proxy.startup_delay_secs;
        tokio::spawn(async move {
            info!("Proxy startup delay: {delay_secs}s (waiting for game servers to reconnect)");
            tokio::time::sleep(Duration::from_secs(delay_secs)).await;
            proxy_registry.set_startup_ready();
        });
    }

    // Only start the TUI when there is an actual TTY attached (e.g. `docker attach`
    // or a local terminal).  In headless / detached-container environments there is
    // no TTY and ratatui would panic, so we fall back to plain log output and just
    // park the task until Ctrl-C.
    if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        tui::run(registry, proxy_registry, routing_store, player_registry, log_buffer).await?;
    } else {
        info!("No TTY detected — running in headless mode (logs only)");
        tokio::signal::ctrl_c().await?;
        info!("Shutting down");
    }

    Ok(())
}
