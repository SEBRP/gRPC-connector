use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Deserialize, Clone)]
pub struct Config {
    pub server: ServerConfig,
    pub tls: TlsConfig,
    pub health: HealthConfig,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ServerConfig {
    pub listen_addr: String,
    /// Optional Prometheus metrics endpoint (e.g. "0.0.0.0:9100")
    pub metrics_bind: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct TlsConfig {
    /// Path to the daemon's TLS server certificate (PEM)
    pub cert_path: String,
    /// Path to the daemon's TLS private key (PEM)
    pub key_path: String,
    /// Path to the CA certificate used to verify game server client certificates (PEM)
    pub client_ca_path: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct HealthConfig {
    pub heartbeat_timeout_secs: u64,
}

impl Config {
    pub fn load(path: &str) -> Result<Self> {
        let content =
            std::fs::read_to_string(path).with_context(|| format!("reading config from {path}"))?;
        let config: Config =
            toml::from_str(&content).with_context(|| "parsing config TOML")?;
        Ok(config)
    }
}

