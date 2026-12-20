use std::fmt;

use thiserror::Error;

/// Runtime configuration loaded from the environment and CLI.
#[derive(Clone)]
pub struct Config {
    /// MySQL DSN (`mysql://...`). Redacted in `Debug` output so credentials never leak.
    /// Empty in demo mode.
    pub database_url: String,
    pub port: u16,
    pub strict_parity: bool,
    pub db_max_connections: u32,
    /// Bind address (`HOST`). Defaults to 127.0.0.1 in demo mode and 0.0.0.0 otherwise.
    pub host: std::net::IpAddr,
    /// Run without MySQL: serve from a seeded in-memory repository (`DEMO_MODE=true` or `--demo`).
    pub demo_mode: bool,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"[REDACTED]")
            .field("port", &self.port)
            .field("host", &self.host)
            .field("strict_parity", &self.strict_parity)
            .field("db_max_connections", &self.db_max_connections)
            .field("demo_mode", &self.demo_mode)
            .finish()
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("missing required database configuration: set DATABASE_URL or DB_HOST/DB_USER/DB_PASSWORD/DB_NAME")]
    MissingDatabaseConfig,
    #[error("invalid PORT value '{0}': expected u16")]
    InvalidPort(String),
    #[error("invalid STRICT_PARITY value '{0}': expected true/false/1/0")]
    InvalidStrictParity(String),
    #[error("invalid DB_MAX_CONNECTIONS value '{0}': expected positive u32")]
    InvalidMaxConnections(String),
    #[error("invalid HOST value '{0}': expected an IP address such as :: or 0.0.0.0")]
    InvalidHost(String),
    #[error("invalid DEMO_MODE value '{0}': expected true/false/1/0")]
    InvalidDemoMode(String),
}

impl Config {
    /// Load configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_env_and_args(std::env::args())
    }

    /// Load configuration from the process environment, treating a `--demo` CLI argument as
    /// `DEMO_MODE=true` so the server can start without any database configuration.
    pub fn from_env_and_args<I: IntoIterator<Item = String>>(args: I) -> Result<Self, ConfigError> {
        let demo_flag = demo_flag_from_args(args);
        Self::from_lookup(|key| {
            if key == "DEMO_MODE" && demo_flag {
                Some("true".to_string())
            } else {
                std::env::var(key).ok()
            }
        })
    }

    /// Load configuration from a key-lookup closure (pure, testable without mutating env).
    pub fn from_lookup<F>(lookup: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let non_empty = |key: &str| {
            lookup(key)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        let demo_mode = match non_empty("DEMO_MODE") {
            Some(raw) => parse_bool(&raw).ok_or(ConfigError::InvalidDemoMode(raw))?,
            None => false,
        };

        let db_setting = |key: &str| if demo_mode { None } else { non_empty(key) };
        let database_url = match db_setting("DATABASE_URL") {
            Some(url) => url,
            None if demo_mode => String::new(),
            None => {
                let host = non_empty("DB_HOST");
                let port = non_empty("DB_PORT").unwrap_or_else(|| "3306".to_string());
                let user = non_empty("DB_USER");
                let password = non_empty("DB_PASSWORD");
                let name = non_empty("DB_NAME");
                match (host, user, password, name) {
                    (Some(host), Some(user), Some(password), Some(name)) => format!(
                        "mysql://{}:{}@{}:{}/{}",
                        encode_userinfo(&user),
                        encode_userinfo(&password),
                        host,
                        port,
                        name
                    ),
                    _ => return Err(ConfigError::MissingDatabaseConfig),
                }
            }
        };

        let port = match non_empty("PORT") {
            Some(raw) => raw
                .parse::<u16>()
                .map_err(|_| ConfigError::InvalidPort(raw))?,
            None => 8080,
        };

        let host = match non_empty("HOST") {
            Some(raw) => raw
                .trim_matches(|c| c == '[' || c == ']')
                .parse::<std::net::IpAddr>()
                .map_err(|_| ConfigError::InvalidHost(raw))?,
            None if demo_mode => std::net::IpAddr::from([127, 0, 0, 1]),
            None => std::net::IpAddr::from([0, 0, 0, 0]),
        };

        let strict_parity = match non_empty("STRICT_PARITY") {
            Some(raw) => parse_bool(&raw).ok_or(ConfigError::InvalidStrictParity(raw))?,
            None => true,
        };

        let db_max_connections = match db_setting("DB_MAX_CONNECTIONS") {
            Some(raw) => raw
                .parse::<u32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or(ConfigError::InvalidMaxConnections(raw))?,
            None => 10,
        };

        Ok(Self {
            database_url,
            port,
            host,
            strict_parity,
            db_max_connections,
            demo_mode,
        })
    }
}

/// True when the CLI arguments contain `--demo` (forces demo mode regardless of env).
pub fn demo_flag_from_args<I: IntoIterator<Item = String>>(args: I) -> bool {
    args.into_iter().any(|arg| arg == "--demo")
}

fn parse_bool(raw: &str) -> Option<bool> {
    match raw.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

/// Percent-encode characters that are unsafe inside URL userinfo components.
fn encode_userinfo(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let is_unreserved =
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if is_unreserved {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}
