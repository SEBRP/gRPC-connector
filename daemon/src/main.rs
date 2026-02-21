mod auth;
mod config;
mod registry;
mod server;

/// Generated protobuf / tonic code.
pub mod proto {
    tonic::include_proto!("multiserver");
}

use std::time::Duration;

use anyhow::{Context, Result};
use tonic::transport::{Certificate, Identity, Server, ServerTlsConfig};
use tracing::{info, warn};

use config::Config;
use proto::multi_server_service_server::MultiServerServiceServer;
use registry::Registry;
use server::MultiServerImpl;

#[tokio::main]
async fn main() -> Result<()> {
    // Initialise tracing (logs)
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    // Load config
    let config = Config::load("config.toml")?;
    let listen_addr = config.server.listen_addr.parse()?;
    let heartbeat_timeout = Duration::from_secs(config.health.heartbeat_timeout_secs);

    info!("configuration loaded");
    info!(%listen_addr, "starting gRPC server");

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
                for (session_id, server_id) in &stale {
                    warn!(%session_id, %server_id, "reaped stale server (heartbeat timeout)");
                    registry.broadcast_server_list_update(server_id);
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
        cert = %config.tls.cert_path,
        client_ca = %config.tls.client_ca_path,
        "TLS (mTLS) configured"
    );

    let service = MultiServerImpl {
        config,
        registry,
    };

    // Start gRPC server with mTLS
    Server::builder()
        .tls_config(tls_config)?
        .add_service(MultiServerServiceServer::new(service))
        .serve(listen_addr)
        .await?;

    Ok(())
}
