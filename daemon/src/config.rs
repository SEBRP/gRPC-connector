use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Deserialize, Clone)]
pub struct Config {
    pub server: ServerConfig,
    pub auth: AuthConfig,
    pub health: HealthConfig,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ServerConfig {
    pub listen_addr: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct AuthConfig {
    /// Map of server_id → token
    pub tokens: HashMap<String, String>,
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

    /// Validate a server_token and return the associated server_id if valid.
    pub fn validate_token(&self, server_id: &str, token: &str) -> bool {
        self.auth
            .tokens
            .get(server_id)
            .map(|expected| expected == token)
            .unwrap_or(false)
    }
}
