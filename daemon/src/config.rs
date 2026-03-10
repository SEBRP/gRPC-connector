use serde::Deserialize;

#[derive(Debug, Deserialize, Clone)]
pub struct Config {
    pub server: ServerConfig,
    pub tls: TlsConfig,
    pub health: HealthConfig,
    #[serde(default)]
    pub logging: LoggingConfig,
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

pub use multi_server_common::config::LoggingConfig;

