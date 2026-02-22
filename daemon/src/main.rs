mod auth;
mod config;
mod log_capture;
mod registry;
mod server;
mod tui;

/// Generated protobuf / tonic code.
pub mod proto {
    tonic::include_proto!("multiserver");
}

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use tonic::transport::{Certificate, Identity, Server, ServerTlsConfig};
use tracing::{info, warn};
use tracing_subscriber::prelude::*;

use config::Config;
use log_capture::{LogBuffer, LogCaptureLayer};
use proto::multi_server_service_server::MultiServerServiceServer;
use registry::Registry;
use server::MultiServerImpl;

#[tokio::main]
async fn main() -> Result<()> {
    // Shared ring-buffer that the TUI reads from.
    let log_buffer: LogBuffer = Arc::new(Mutex::new(VecDeque::with_capacity(250)));

    // Tracing → custom capture layer only (no fmt to stdout — the TUI owns the terminal).
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .with(LogCaptureLayer::new(log_buffer.clone(), 250))
        .init();

    // Load config
    let config = Config::load("config.toml")?;
    let listen_addr = config.server.listen_addr.parse()?;
    let heartbeat_timeout = Duration::from_secs(config.health.heartbeat_timeout_secs);

    info!("Daemon Config Loaded");
    info!("Starting gRPC server on {listen_addr}");

    // Build registry & service
    let registry = Registry::new(256);

    // Spawn a background task to broadcast the total network player count every minute
    {
        let registry = registry.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(60));
            interval.tick().await; // skip the immediate first tick
            loop {
                interval.tick().await;
                registry.broadcast_network_count();
            }
        });
    }

    // Spawn a background task to reap stale servers
    {
        let registry = registry.clone();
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
                    registry.broadcast_server_list_update(&server.server_id);
                }
            }
        });
    }

    // Load TLS materials before config is consumed by the service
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
        config,
        registry: registry.clone(),
    };

    // Build the gRPC server and spawn it as a background task so the TUI can
    // run on the main task (it needs to own the terminal).
    let mut grpc_server = Server::builder().tls_config(tls_config)?;
    tokio::spawn(async move {
        if let Err(e) = grpc_server
            .add_service(MultiServerServiceServer::new(service))
            .serve(listen_addr)
            .await
        {
            tracing::error!("gRPC server crashed: {e}");
        }
    });

    // Run the TUI — blocks until the user presses q / Esc / Ctrl+C.
    tui::run(registry, log_buffer).await?;

    Ok(())
}
