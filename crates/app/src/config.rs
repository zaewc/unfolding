use std::{env::VarError, net::SocketAddr};
use tracing::level_filters::LevelFilter;

#[derive(Debug)]
pub struct Config {
    pub bind: SocketAddr,
    pub log_level: LevelFilter,
    /// Required by worker mode; the API does not use the database yet.
    pub database_url: Option<DatabaseUrl>,
}

/// A connection string that may embed a password; `Debug` never prints it.
pub struct DatabaseUrl(String);

impl DatabaseUrl {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for DatabaseUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DatabaseUrl(<redacted>)")
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Self::from_lookup(|name| std::env::var(name))
    }

    fn from_lookup(lookup: impl Fn(&str) -> Result<String, VarError>) -> Result<Self, String> {
        fn value(
            lookup: &impl Fn(&str) -> Result<String, VarError>,
            name: &str,
            default: &str,
        ) -> Result<String, String> {
            match lookup(name) {
                Ok(value) => Ok(value),
                Err(VarError::NotPresent) => Ok(default.into()),
                Err(_) => Err(format!("{name} must be valid Unicode")),
            }
        }
        Ok(Self {
            bind: value(&lookup, "UNFOLDING_BIND", "127.0.0.1:3001")?
                .parse()
                .map_err(|_| "UNFOLDING_BIND must be an IP address and port")?,
            log_level: value(&lookup, "UNFOLDING_LOG_LEVEL", "info")?
                .parse()
                .map_err(|_| "UNFOLDING_LOG_LEVEL must be off/error/warn/info/debug/trace")?,
            database_url: match lookup("UNFOLDING_DATABASE_URL") {
                Ok(url) if !url.is_empty() => Some(DatabaseUrl(url)),
                Ok(_) | Err(VarError::NotPresent) => None,
                Err(_) => return Err("UNFOLDING_DATABASE_URL must be valid Unicode".into()),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_overrides() {
        let default = Config::from_lookup(|_| Err(VarError::NotPresent)).unwrap();
        assert_eq!(default.bind.to_string(), "127.0.0.1:3001");
        assert_eq!(default.log_level, LevelFilter::INFO);
        let config = Config::from_lookup(|key| {
            Ok(if key == "UNFOLDING_BIND" {
                "[::1]:4000".into()
            } else {
                "debug".into()
            })
        })
        .unwrap();
        assert_eq!(config.bind.to_string(), "[::1]:4000");
        assert_eq!(config.log_level, LevelFilter::DEBUG);
    }

    #[test]
    fn database_url_is_optional_and_never_debug_printed() {
        assert!(
            Config::from_lookup(|_| Err(VarError::NotPresent))
                .unwrap()
                .database_url
                .is_none()
        );
        let config = Config::from_lookup(|key| match key {
            "UNFOLDING_DATABASE_URL" => Ok("postgres://user:hunter2@db/app".into()),
            _ => Err(VarError::NotPresent),
        })
        .unwrap();
        assert_eq!(
            config.database_url.as_ref().unwrap().expose(),
            "postgres://user:hunter2@db/app"
        );
        assert!(!format!("{config:?}").contains("hunter2"));
    }

    #[test]
    fn invalid_config_names_the_setting_without_echoing_values() {
        for key in ["UNFOLDING_BIND", "UNFOLDING_LOG_LEVEL"] {
            let error = Config::from_lookup(|name| {
                if name == key {
                    Ok("sensitive-invalid-input".into())
                } else {
                    Err(VarError::NotPresent)
                }
            })
            .unwrap_err();
            assert!(error.contains(key));
            assert!(!error.contains("sensitive-invalid-input"));
        }
    }
}
