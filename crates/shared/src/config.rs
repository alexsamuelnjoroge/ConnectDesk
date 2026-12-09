//! Configuration loaded from environment variables.

use std::net::SocketAddr;

/// Errors raised while reading configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("environment variable {name} has an invalid value {value:?}: {reason}")]
    Invalid {
        name: &'static str,
        value: String,
        reason: String,
    },
}

/// Settings for the HTTP API process.
#[derive(Debug, Clone)]
pub struct ApiConfig {
    /// Address the HTTP server listens on.
    pub bind_addr: SocketAddr,
}

impl ApiConfig {
    pub const DEFAULT_BIND_ADDR: &'static str = "127.0.0.1:8080";

    /// Reads configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Reads configuration through `lookup`, so tests need not touch the
    /// real process environment.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let raw = lookup("API_BIND_ADDR").unwrap_or_else(|| Self::DEFAULT_BIND_ADDR.to_owned());
        let bind_addr =
            raw.parse()
                .map_err(|e: std::net::AddrParseError| ConfigError::Invalid {
                    name: "API_BIND_ADDR",
                    value: raw.clone(),
                    reason: e.to_string(),
                })?;
        Ok(Self { bind_addr })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_when_unset() {
        let cfg = ApiConfig::from_lookup(|_| None).unwrap();
        assert_eq!(cfg.bind_addr.to_string(), ApiConfig::DEFAULT_BIND_ADDR);
    }

    #[test]
    fn reads_bind_addr() {
        let cfg = ApiConfig::from_lookup(|_| Some("0.0.0.0:9000".into())).unwrap();
        assert_eq!(cfg.bind_addr.port(), 9000);
    }

    #[test]
    fn rejects_invalid_bind_addr() {
        let err = ApiConfig::from_lookup(|_| Some("not-an-address".into())).unwrap_err();
        assert!(err.to_string().contains("API_BIND_ADDR"));
    }
}
