//! Configuration loaded from environment variables.

use std::fmt;
use std::net::SocketAddr;

/// Errors raised while reading configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("environment variable {name} is required but not set")]
    Missing { name: &'static str },
    #[error("environment variable {name} has an invalid value: {reason}")]
    Invalid { name: &'static str, reason: String },
}

/// Settings for the HTTP API process.
#[derive(Clone)]
pub struct ApiConfig {
    /// Address the HTTP server listens on.
    pub bind_addr: SocketAddr,
    /// PostgreSQL connection URL. Contains a password: never log it.
    pub database_url: String,
    /// Upper bound on pooled database connections.
    pub database_max_connections: u32,
    /// Origin of the web app, e.g. `https://app.example.com`. State-changing
    /// requests must come from it (CSRF check). An `https` origin also
    /// makes the session cookie `Secure`.
    pub app_origin: String,
}

impl ApiConfig {
    pub const DEFAULT_BIND_ADDR: &'static str = "127.0.0.1:8080";
    pub const DEFAULT_DATABASE_MAX_CONNECTIONS: u32 = 10;
    pub const DEFAULT_APP_ORIGIN: &'static str = "http://localhost:3000";

    /// Reads configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Reads configuration through `lookup`, so tests need not touch the
    /// real process environment.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let bind_addr = match lookup("API_BIND_ADDR") {
            Some(raw) => parse("API_BIND_ADDR", &raw)?,
            None => parse("API_BIND_ADDR", Self::DEFAULT_BIND_ADDR)?,
        };
        let database_url = lookup("DATABASE_URL")
            .filter(|v| !v.trim().is_empty())
            .ok_or(ConfigError::Missing {
                name: "DATABASE_URL",
            })?;
        let database_max_connections = match lookup("DATABASE_MAX_CONNECTIONS") {
            Some(raw) => parse("DATABASE_MAX_CONNECTIONS", &raw)?,
            None => Self::DEFAULT_DATABASE_MAX_CONNECTIONS,
        };
        if database_max_connections == 0 {
            return Err(ConfigError::Invalid {
                name: "DATABASE_MAX_CONNECTIONS",
                reason: "must be at least 1".into(),
            });
        }
        let app_origin = parse_origin(
            lookup("APP_ORIGIN").unwrap_or_else(|| Self::DEFAULT_APP_ORIGIN.to_owned()),
        )?;
        Ok(Self {
            bind_addr,
            database_url,
            database_max_connections,
            app_origin,
        })
    }

    /// Cookies are `Secure` unless the app is served over plain http
    /// (local development).
    pub fn cookie_secure(&self) -> bool {
        self.app_origin.starts_with("https://")
    }
}

/// Accepts `scheme://host[:port]` with no path, as browsers send in `Origin`.
fn parse_origin(raw: String) -> Result<String, ConfigError> {
    let value = raw.trim().trim_end_matches('/').to_owned();
    let invalid = |reason: &str| ConfigError::Invalid {
        name: "APP_ORIGIN",
        reason: reason.into(),
    };
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
        .ok_or_else(|| invalid("must start with http:// or https://"))?;
    if rest.is_empty() || rest.contains('/') || rest.contains(char::is_whitespace) {
        return Err(invalid("must be scheme://host[:port] without a path"));
    }
    Ok(value)
}

/// Hand-written so the database password can never reach a log line.
impl fmt::Debug for ApiConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiConfig")
            .field("bind_addr", &self.bind_addr)
            .field("database_url", &"<redacted>")
            .field("database_max_connections", &self.database_max_connections)
            .field("app_origin", &self.app_origin)
            .finish()
    }
}

fn parse<T>(name: &'static str, raw: &str) -> Result<T, ConfigError>
where
    T: std::str::FromStr,
    T::Err: fmt::Display,
{
    raw.trim()
        .parse()
        .map_err(|e: T::Err| ConfigError::Invalid {
            name,
            reason: e.to_string(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "postgres://user:s3cret@localhost/db";

    fn lookup<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            vars.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| (*v).to_owned())
        }
    }

    #[test]
    fn defaults_when_optional_vars_unset() {
        let cfg = ApiConfig::from_lookup(lookup(&[("DATABASE_URL", URL)])).unwrap();
        assert_eq!(cfg.bind_addr.to_string(), ApiConfig::DEFAULT_BIND_ADDR);
        assert_eq!(
            cfg.database_max_connections,
            ApiConfig::DEFAULT_DATABASE_MAX_CONNECTIONS
        );
    }

    #[test]
    fn reads_all_vars() {
        let cfg = ApiConfig::from_lookup(lookup(&[
            ("API_BIND_ADDR", "0.0.0.0:9000"),
            ("DATABASE_URL", URL),
            ("DATABASE_MAX_CONNECTIONS", "20"),
        ]))
        .unwrap();
        assert_eq!(cfg.bind_addr.port(), 9000);
        assert_eq!(cfg.database_max_connections, 20);
    }

    #[test]
    fn requires_database_url() {
        let err = ApiConfig::from_lookup(lookup(&[])).unwrap_err();
        assert!(matches!(
            err,
            ConfigError::Missing {
                name: "DATABASE_URL"
            }
        ));
    }

    #[test]
    fn rejects_invalid_values() {
        let bad_addr = lookup(&[("DATABASE_URL", URL), ("API_BIND_ADDR", "nope")]);
        assert!(ApiConfig::from_lookup(bad_addr).is_err());
        let zero = lookup(&[("DATABASE_URL", URL), ("DATABASE_MAX_CONNECTIONS", "0")]);
        assert!(ApiConfig::from_lookup(zero).is_err());
    }

    #[test]
    fn app_origin_defaults_and_validates() {
        let cfg = ApiConfig::from_lookup(lookup(&[("DATABASE_URL", URL)])).unwrap();
        assert_eq!(cfg.app_origin, "http://localhost:3000");
        assert!(!cfg.cookie_secure());

        let cfg = ApiConfig::from_lookup(lookup(&[
            ("DATABASE_URL", URL),
            ("APP_ORIGIN", "https://app.example.com/"),
        ]))
        .unwrap();
        assert_eq!(cfg.app_origin, "https://app.example.com");
        assert!(cfg.cookie_secure());

        for bad in [
            "app.example.com",
            "https://",
            "https://a.com/path",
            "ftp://a.com",
        ] {
            let vars = [("DATABASE_URL", URL), ("APP_ORIGIN", bad)];
            assert!(ApiConfig::from_lookup(lookup(&vars)).is_err(), "{bad}");
        }
    }

    #[test]
    fn debug_output_hides_database_password() {
        let cfg = ApiConfig::from_lookup(lookup(&[("DATABASE_URL", URL)])).unwrap();
        assert!(!format!("{cfg:?}").contains("s3cret"));
    }
}
