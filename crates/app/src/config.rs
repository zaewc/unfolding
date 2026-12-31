use std::{env::VarError, net::SocketAddr};
use tracing::level_filters::LevelFilter;

/// Longest allowed `UNFOLDING_PURGE_INTERVAL_SECS` (one day). The #101 deletion target in
/// `purge` counts on it.
pub const MAX_PURGE_INTERVAL_SECS: u64 = 86_400;

#[derive(Debug)]
pub struct Config {
    pub bind: SocketAddr,
    pub log_level: LevelFilter,
    /// Required by worker mode; the API does not use the database yet.
    pub database_url: Option<DatabaseUrl>,
    /// GitHub App login; `None` leaves the auth routes unmounted.
    pub github: Option<GithubApp>,
    /// GitHub webhook secret; `None` leaves the webhook route unmounted.
    pub webhook_secret: Option<Secret>,
    pub webhook_installation_scope: Option<(i64, &'static str)>,
    /// The browser origin of the web app (CSRF check and post-login redirect).
    pub web_origin: String,
    /// Opens consent for external AI transfer (C3/C4). Default off; stays off
    /// until the written provider source (#99) and legal review are recorded.
    pub external_ai_transfer_enabled: bool,
    /// Separate switch for C4 (#369). Default off; the flag above never opens it.
    pub external_image_transfer_enabled: bool,
    /// Interval of the worker's cleanup of dead sessions and connection states (#412).
    pub purge_interval: std::time::Duration,
    /// Analysis of real repositories (#608, #609). Off by default: results are stored even
    /// without AI, so it stays off until the legal review of retention (#101) ends.
    pub analysis_enabled: bool,
    /// Document upload intake (#257). Off by default and also off while
    /// `document_max_bytes` is unset: there is deliberately no default cap.
    pub document_upload_enabled: bool,
    pub document_max_bytes: Option<u64>,
    /// Unreviewed documents are deleted after this many days (#101 decision: 14).
    pub document_retention_days: i32,
    /// GitHub user ids that may use the operator routes (#461, #587). Empty: routes off.
    pub operator_github_ids: Vec<i64>,
    /// Live documents per user (#509): `UNFOLDING_DOCUMENT_QUOTA_COUNT` (default 20)
    /// and `UNFOLDING_DOCUMENT_QUOTA_BYTES` (default 200 MiB, at least the upload cap).
    pub document_quota: unfolding_domain::document::Quota,
    /// Preview parses at once (#509), `UNFOLDING_PREVIEW_MAX_CONCURRENT` (default 2).
    pub preview_max_concurrent: usize,
    /// Request limits (#509), each `UNFOLDING_RATE_LIMIT_*` as `<burst>/<seconds>`.
    pub rate_limits: crate::rate_limit::Limits,
    /// Platform trial AI account limits (#40, #69), `UNFOLDING_AI_*`. The per-user cap
    /// is always set here; user-delegated accounts pass `None` instead.
    pub ai_platform_limits: unfolding_domain::ai::budget::Limits,
}

#[derive(Debug)]
pub struct GithubApp {
    pub client_id: String,
    pub client_secret: Secret,
    pub redirect_uri: String,
    /// App install/setup routes (#282) mount only when the slug is set.
    pub app_slug: Option<String>,
    /// User-authorization callback for connect-time re-authentication.
    pub reauthorize_uri: String,
}

/// A credential; `Debug` never prints it.
pub struct Secret(String);

impl Secret {
    pub(crate) fn new(value: String) -> Self {
        Self(value)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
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
        let config = Self {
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
            github: Self::github(&lookup)?,
            webhook_installation_scope: match (
                lookup("UNFOLDING_GITHUB_APP_ID"),
                lookup("UNFOLDING_GITHUB_ENVIRONMENT"),
            ) {
                (Err(VarError::NotPresent), Err(VarError::NotPresent)) => None,
                (Ok(app), Ok(environment)) => {
                    let app = app
                        .parse::<i64>()
                        .ok()
                        .filter(|id| *id > 0)
                        .ok_or("invalid GitHub webhook App ID")?;
                    let environment = match environment.as_str() {
                        "development" => "development",
                        "production" => "production",
                        _ => return Err("invalid GitHub webhook environment".into()),
                    };
                    Some((app, environment))
                }
                _ => {
                    return Err("GitHub webhook App ID and environment must be set together".into());
                }
            },
            webhook_secret: match lookup("UNFOLDING_GITHUB_WEBHOOK_SECRET") {
                Ok(secret) if !secret.is_empty() => Some(Secret(secret)),
                Ok(_) | Err(VarError::NotPresent) => None,
                Err(_) => {
                    return Err("UNFOLDING_GITHUB_WEBHOOK_SECRET must be valid Unicode".into());
                }
            },
            web_origin: web_origin(value(
                &lookup,
                "UNFOLDING_WEB_ORIGIN",
                "http://127.0.0.1:3000",
            )?)?,
            external_ai_transfer_enabled: match value(
                &lookup,
                "UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED",
                "false",
            )?
            .as_str()
            {
                "true" => true,
                "false" => false,
                _ => {
                    return Err(
                        "UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED must be true or false".into(),
                    );
                }
            },
            purge_interval: std::time::Duration::from_secs(
                value(&lookup, "UNFOLDING_PURGE_INTERVAL_SECS", "3600")?
                    .parse::<u64>()
                    .ok()
                    .filter(|n| (1..=MAX_PURGE_INTERVAL_SECS).contains(n))
                    .ok_or("UNFOLDING_PURGE_INTERVAL_SECS must be 1 to 86400")?,
            ),
            external_image_transfer_enabled: match value(
                &lookup,
                "UNFOLDING_EXTERNAL_IMAGE_TRANSFER_ENABLED",
                "false",
            )?
            .as_str()
            {
                "true" => true,
                "false" => false,
                _ => {
                    return Err(
                        "UNFOLDING_EXTERNAL_IMAGE_TRANSFER_ENABLED must be true or false".into(),
                    );
                }
            },
            analysis_enabled: match value(&lookup, "UNFOLDING_ANALYSIS_ENABLED", "false")?.as_str()
            {
                "true" => true,
                "false" => false,
                _ => return Err("UNFOLDING_ANALYSIS_ENABLED must be true or false".into()),
            },
            document_upload_enabled: match value(
                &lookup,
                "UNFOLDING_DOCUMENT_UPLOAD_ENABLED",
                "false",
            )?
            .as_str()
            {
                "true" => true,
                "false" => false,
                _ => return Err("UNFOLDING_DOCUMENT_UPLOAD_ENABLED must be true or false".into()),
            },
            document_max_bytes: match lookup("UNFOLDING_DOCUMENT_MAX_BYTES") {
                Ok(v) if v.is_empty() => None,
                Ok(v) => Some(
                    v.parse::<u64>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or("UNFOLDING_DOCUMENT_MAX_BYTES must be a positive integer")?,
                ),
                Err(VarError::NotPresent) => None,
                Err(_) => return Err("UNFOLDING_DOCUMENT_MAX_BYTES must be valid Unicode".into()),
            },
            document_retention_days: value(&lookup, "UNFOLDING_DOCUMENT_RETENTION_DAYS", "14")?
                .parse::<i32>()
                .ok()
                .filter(|n| (1..=365).contains(n))
                .ok_or("UNFOLDING_DOCUMENT_RETENTION_DAYS must be 1 to 365")?,
            operator_github_ids: value(&lookup, "UNFOLDING_OPERATOR_GITHUB_IDS", "")?
                .split(',')
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(|id| id.parse::<i64>().ok().filter(|n| *n > 0))
                .collect::<Option<_>>()
                .ok_or("UNFOLDING_OPERATOR_GITHUB_IDS must be comma-separated GitHub user ids")?,
            document_quota: unfolding_domain::document::Quota {
                max_documents: value(&lookup, "UNFOLDING_DOCUMENT_QUOTA_COUNT", "20")?
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=10_000).contains(n))
                    .ok_or("UNFOLDING_DOCUMENT_QUOTA_COUNT must be 1 to 10000")?,
                max_bytes: value(&lookup, "UNFOLDING_DOCUMENT_QUOTA_BYTES", "209715200")?
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("UNFOLDING_DOCUMENT_QUOTA_BYTES must be a positive integer")?,
            },
            preview_max_concurrent: value(&lookup, "UNFOLDING_PREVIEW_MAX_CONCURRENT", "2")?
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=64).contains(n))
                .ok_or("UNFOLDING_PREVIEW_MAX_CONCURRENT must be 1 to 64")?,
            rate_limits: {
                let defaults = crate::rate_limit::Limits::default();
                let rule = |name: &str, default: crate::rate_limit::Rule| match lookup(name) {
                    Err(VarError::NotPresent) => Ok(default),
                    Ok(v) => crate::rate_limit::Rule::parse(&v)
                        .ok_or(format!("{name} must be <burst>/<seconds>, each 1 to 86400")),
                    Err(_) => Err(format!("{name} must be valid Unicode")),
                };
                crate::rate_limit::Limits {
                    // A login is two requests (login, callback) that share the bucket.
                    auth_per_ip: rule("UNFOLDING_RATE_LIMIT_AUTH", defaults.auth_per_ip)
                        .and_then(|r| match r.burst {
                            1 => Err("UNFOLDING_RATE_LIMIT_AUTH needs a burst of at least 2 (login and callback)".into()),
                            _ => Ok(r),
                        })?,
                    github_per_user: rule("UNFOLDING_RATE_LIMIT_GITHUB", defaults.github_per_user)?,
                    documents_per_user: rule(
                        "UNFOLDING_RATE_LIMIT_DOCUMENTS",
                        defaults.documents_per_user,
                    )?,
                    webhook_failures_per_ip: rule(
                        "UNFOLDING_RATE_LIMIT_WEBHOOK_FAILURES",
                        defaults.webhook_failures_per_ip,
                    )?,
                }
            },
            ai_platform_limits: ai_platform_limits(&lookup)?,
        };
        // A single upload at the cap must fit in an empty quota.
        if config
            .document_max_bytes
            .is_some_and(|cap| cap > config.document_quota.max_bytes)
        {
            return Err(
                "UNFOLDING_DOCUMENT_QUOTA_BYTES must be at least UNFOLDING_DOCUMENT_MAX_BYTES"
                    .into(),
            );
        }
        Ok(config)
    }
}

/// Builds the platform trial account's AI limits for the job that calls AI. Defaults
/// are proposals until #40 sets the numbers: the provider's public llm default
/// (10,000 credits a day, one call at a time), a 20% margin and 2,000 credits a
/// user a day (one initial analysis plus 20 lessons in the capacity scenario).
fn ai_platform_limits(
    lookup: &impl Fn(&str) -> Result<String, VarError>,
) -> Result<unfolding_domain::ai::budget::Limits, String> {
    let number = |name: &str, default: u64, range: std::ops::RangeInclusive<u64>| {
        let raw = match lookup(name) {
            Ok(value) => value,
            Err(VarError::NotPresent) => return Ok(default),
            Err(_) => return Err(format!("{name} must be valid Unicode")),
        };
        raw.parse::<u64>()
            .ok()
            .filter(|n| range.contains(n))
            .ok_or(format!(
                "{name} must be {} to {}",
                range.start(),
                range.end()
            ))
    };
    Ok(unfolding_domain::ai::budget::Limits {
        daily_micro_credits: number(
            "UNFOLDING_AI_DAILY_MICRO_CREDITS",
            10_000_000_000,
            1..=u64::MAX,
        )?,
        concurrent_calls: number("UNFOLDING_AI_CONCURRENT_CALLS", 1, 1..=64)? as u32,
        margin_percent: number("UNFOLDING_AI_MARGIN_PERCENT", 20, 0..=1_000)? as u32,
        // No "off" value: the platform account always caps each user (fail closed).
        user_daily_micro_credits: Some(number(
            "UNFOLDING_AI_USER_DAILY_MICRO_CREDITS",
            2_000_000_000,
            1..=u64::MAX,
        )?),
    })
}

/// A bare http(s) origin: scheme, host (or `[v6]`) and optional port, nothing else.
/// The value is compared byte-for-byte with `Origin` and used in a redirect
/// header, so anything outside this character set is refused.
fn web_origin(origin: String) -> Result<String, String> {
    let host = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"));
    match host {
        Some(host)
            if !host.is_empty()
                && host
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-:[]".contains(&c)) =>
        {
            // Cookies are Secure only over https, so plain http is local development only (#510).
            if origin.starts_with("http://") && !is_loopback(host) {
                return Err(
                    "UNFOLDING_WEB_ORIGIN must use https:// unless it is a loopback host".into(),
                );
            }
            Ok(origin)
        }
        _ => Err("UNFOLDING_WEB_ORIGIN must be an origin like http://127.0.0.1:3000".into()),
    }
}

/// `localhost`, `127.0.0.0/8` or `[::1]`, with or without a port.
fn is_loopback(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    name.eq_ignore_ascii_case("localhost")
        || name
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

impl Config {
    fn github(
        lookup: &impl Fn(&str) -> Result<String, VarError>,
    ) -> Result<Option<GithubApp>, String> {
        let get = |name: &str| match lookup(name) {
            Ok(value) if !value.is_empty() => Ok(Some(value)),
            Ok(_) | Err(VarError::NotPresent) => Ok(None),
            Err(_) => Err(format!("{name} must be valid Unicode")),
        };
        let id = get("UNFOLDING_GITHUB_CLIENT_ID")?;
        let secret = get("UNFOLDING_GITHUB_CLIENT_SECRET")?;
        let redirect = get("UNFOLDING_GITHUB_REDIRECT_URI")?
            .unwrap_or_else(|| "http://127.0.0.1:3001/auth/github/callback".into());
        let reauthorize_uri = get("UNFOLDING_GITHUB_REAUTHORIZE_URI")?
            .unwrap_or_else(|| "http://127.0.0.1:3001/integrations/github/reauthorize".into());
        // The slug is placed in a URL path: GitHub slugs are letters, digits and '-'.
        let app_slug = match get("UNFOLDING_GITHUB_APP_SLUG")? {
            Some(slug)
                if slug.len() <= 100
                    && slug.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') =>
            {
                Some(slug)
            }
            Some(_) => {
                return Err("UNFOLDING_GITHUB_APP_SLUG must be letters, digits and '-'".into());
            }
            None => None,
        };
        match (id, secret) {
            (None, None) => Ok(None),
            (Some(client_id), Some(secret)) => Ok(Some(GithubApp {
                client_id,
                client_secret: Secret(secret),
                redirect_uri: redirect,
                app_slug,
                reauthorize_uri,
            })),
            _ => Err(
                "UNFOLDING_GITHUB_CLIENT_ID and UNFOLDING_GITHUB_CLIENT_SECRET must be set together"
                    .into(),
            ),
        }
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
        let config = Config::from_lookup(|key| match key {
            "UNFOLDING_BIND" => Ok("[::1]:4000".into()),
            "UNFOLDING_LOG_LEVEL" => Ok("debug".into()),
            _ => Err(VarError::NotPresent),
        })
        .unwrap();
        assert_eq!(config.bind.to_string(), "[::1]:4000");
        assert_eq!(config.log_level, LevelFilter::DEBUG);
    }

    #[test]
    fn operator_ids_are_optional_numbers() {
        let ids = |v: &'static str| {
            Config::from_lookup(move |key| match key {
                "UNFOLDING_OPERATOR_GITHUB_IDS" => Ok(v.into()),
                _ => Err(VarError::NotPresent),
            })
            .map(|c| c.operator_github_ids)
        };
        assert!(ids("").unwrap().is_empty());
        assert_eq!(ids("12, 34").unwrap(), [12, 34]);
        assert!(ids("octocat").is_err());
        assert!(ids("-1").is_err());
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

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Result<String, VarError> + 'a {
        move |key| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| (*v).to_owned())
                .ok_or(VarError::NotPresent)
        }
    }

    #[test]
    fn github_login_needs_both_settings_and_hides_the_secret() {
        assert!(Config::from_lookup(env(&[])).unwrap().github.is_none());
        let config = Config::from_lookup(env(&[
            ("UNFOLDING_GITHUB_CLIENT_ID", "Iv1.x"),
            ("UNFOLDING_GITHUB_CLIENT_SECRET", "hunter2"),
        ]))
        .unwrap();
        let github = config.github.as_ref().unwrap();
        assert_eq!(github.client_secret.expose(), "hunter2");
        assert_eq!(
            github.redirect_uri,
            "http://127.0.0.1:3001/auth/github/callback"
        );
        assert!(!format!("{config:?}").contains("hunter2"));
        assert_eq!(github.app_slug, None);
        let slugged = |slug| {
            Config::from_lookup(env(&[
                ("UNFOLDING_GITHUB_CLIENT_ID", "Iv1.x"),
                ("UNFOLDING_GITHUB_CLIENT_SECRET", "hunter2"),
                ("UNFOLDING_GITHUB_APP_SLUG", slug),
            ]))
        };
        let dev = slugged("unfolding-dev").unwrap().github.unwrap();
        assert_eq!(dev.app_slug.as_deref(), Some("unfolding-dev"));
        assert!(slugged("x/../y").is_err());
        let half =
            Config::from_lookup(env(&[("UNFOLDING_GITHUB_CLIENT_ID", "Iv1.x")])).unwrap_err();
        assert!(half.contains("UNFOLDING_GITHUB_CLIENT_SECRET") && !half.contains("Iv1.x"));
    }

    #[test]
    fn webhook_secret_is_optional_and_hidden() {
        assert!(
            Config::from_lookup(env(&[]))
                .unwrap()
                .webhook_secret
                .is_none()
        );
        let config =
            Config::from_lookup(env(&[("UNFOLDING_GITHUB_WEBHOOK_SECRET", "hunter2")])).unwrap();
        assert_eq!(config.webhook_secret.as_ref().unwrap().expose(), "hunter2");
        assert!(!format!("{config:?}").contains("hunter2"));
    }

    #[test]
    fn webhook_installation_scope_requires_valid_paired_configuration() {
        for (app, environment) in [
            ("10", "development"),
            ("11", "production"),
            ("0", "development"),
            ("10", "unknown"),
        ] {
            let values = [
                ("UNFOLDING_GITHUB_APP_ID", app),
                ("UNFOLDING_GITHUB_ENVIRONMENT", environment),
            ];
            let result = Config::from_lookup(env(&values));
            assert_eq!(result.is_ok(), app != "0" && environment != "unknown");
        }
        assert!(Config::from_lookup(env(&[("UNFOLDING_GITHUB_APP_ID", "10")])).is_err());
    }

    #[test]
    fn external_ai_transfer_is_off_unless_explicitly_true() {
        let off = Config::from_lookup(env(&[])).unwrap();
        assert!(!off.external_ai_transfer_enabled);
        let on = [("UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED", "true")];
        let on = Config::from_lookup(env(&on)).unwrap();
        assert!(on.external_ai_transfer_enabled);
        for bad in ["1", "yes", "TRUE", ""] {
            let pairs = [("UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED", bad)];
            assert!(Config::from_lookup(env(&pairs)).is_err(), "{bad}");
        }
    }

    #[test]
    fn document_quota_and_preview_concurrency_default_and_validate() {
        let default = Config::from_lookup(env(&[])).unwrap();
        assert_eq!(default.document_quota.max_documents, 20);
        assert_eq!(default.document_quota.max_bytes, 200 << 20);
        assert_eq!(default.preview_max_concurrent, 2);
        for (name, bad) in [
            ("UNFOLDING_DOCUMENT_QUOTA_COUNT", "0"),
            ("UNFOLDING_DOCUMENT_QUOTA_BYTES", "0"),
            ("UNFOLDING_PREVIEW_MAX_CONCURRENT", "0"),
            ("UNFOLDING_PREVIEW_MAX_CONCURRENT", "65"),
        ] {
            let error = Config::from_lookup(env(&[(name, bad)])).unwrap_err();
            assert!(error.contains(name), "{name}={bad}");
        }
        let small = [
            ("UNFOLDING_DOCUMENT_MAX_BYTES", "100"),
            ("UNFOLDING_DOCUMENT_QUOTA_BYTES", "99"),
        ];
        assert!(Config::from_lookup(env(&small)).is_err());
    }

    #[test]
    fn rate_limits_default_and_parse_burst_per_window() {
        use crate::rate_limit::{Limits, Rule};
        assert_eq!(
            Config::from_lookup(env(&[])).unwrap().rate_limits,
            Limits::default()
        );
        let set = [("UNFOLDING_RATE_LIMIT_DOCUMENTS", "3/120")];
        let limits = Config::from_lookup(env(&set)).unwrap().rate_limits;
        assert_eq!(limits.documents_per_user, Rule::new(3, 120));
        assert_eq!(limits.auth_per_ip, Limits::default().auth_per_ip);
        for bad in ["", "0/60", "1/60", "10", "10/0", "x/y"] {
            let pairs = [("UNFOLDING_RATE_LIMIT_AUTH", bad)];
            let error = Config::from_lookup(env(&pairs)).unwrap_err();
            assert!(error.contains("UNFOLDING_RATE_LIMIT_AUTH"), "{bad}");
        }
    }

    #[test]
    fn ai_platform_limits_default_and_validate() {
        use unfolding_domain::ai::budget::Limits;
        assert_eq!(
            Config::from_lookup(env(&[])).unwrap().ai_platform_limits,
            Limits {
                daily_micro_credits: 10_000_000_000,
                concurrent_calls: 1,
                margin_percent: 20,
                user_daily_micro_credits: Some(2_000_000_000),
            }
        );
        let set = [
            ("UNFOLDING_AI_DAILY_MICRO_CREDITS", "5000"),
            ("UNFOLDING_AI_CONCURRENT_CALLS", "4"),
            ("UNFOLDING_AI_MARGIN_PERCENT", "0"),
            ("UNFOLDING_AI_USER_DAILY_MICRO_CREDITS", "300"),
        ];
        let limits = Config::from_lookup(env(&set)).unwrap().ai_platform_limits;
        assert_eq!(
            limits,
            Limits {
                daily_micro_credits: 5000,
                concurrent_calls: 4,
                margin_percent: 0,
                user_daily_micro_credits: Some(300),
            }
        );
        for (name, bad) in [
            ("UNFOLDING_AI_DAILY_MICRO_CREDITS", "0"),
            ("UNFOLDING_AI_DAILY_MICRO_CREDITS", "-1"),
            ("UNFOLDING_AI_CONCURRENT_CALLS", "0"),
            ("UNFOLDING_AI_CONCURRENT_CALLS", "65"),
            ("UNFOLDING_AI_MARGIN_PERCENT", "1001"),
            ("UNFOLDING_AI_USER_DAILY_MICRO_CREDITS", "0"),
            ("UNFOLDING_AI_USER_DAILY_MICRO_CREDITS", ""),
            ("UNFOLDING_AI_USER_DAILY_MICRO_CREDITS", "x"),
        ] {
            let error = Config::from_lookup(env(&[(name, bad)])).unwrap_err();
            assert!(error.contains(name), "{name}={bad}");
        }
    }

    #[test]
    fn purge_interval_defaults_to_one_hour_and_is_bounded() {
        let default = Config::from_lookup(env(&[])).unwrap();
        assert_eq!(default.purge_interval.as_secs(), 3600);
        let set = [("UNFOLDING_PURGE_INTERVAL_SECS", "60")];
        assert_eq!(
            Config::from_lookup(env(&set))
                .unwrap()
                .purge_interval
                .as_secs(),
            60
        );
        for bad in ["0", "86401", "-1", "x", ""] {
            let pairs = [("UNFOLDING_PURGE_INTERVAL_SECS", bad)];
            assert!(Config::from_lookup(env(&pairs)).is_err(), "{bad}");
        }
    }

    #[test]
    fn analysis_is_independent_and_off_by_default() {
        let transfer = [("UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED", "true")];
        assert!(
            !Config::from_lookup(env(&transfer))
                .unwrap()
                .analysis_enabled
        );
        let on = Config::from_lookup(env(&[("UNFOLDING_ANALYSIS_ENABLED", "true")])).unwrap();
        assert!(on.analysis_enabled && !on.external_ai_transfer_enabled);
        for bad in ["yes", "1", ""] {
            assert!(Config::from_lookup(env(&[("UNFOLDING_ANALYSIS_ENABLED", bad)])).is_err());
        }
    }

    #[test]
    fn external_image_transfer_is_independent_and_off_by_default() {
        let on = [("UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED", "true")];
        assert!(
            !Config::from_lookup(env(&on))
                .unwrap()
                .external_image_transfer_enabled
        );
        let img = [("UNFOLDING_EXTERNAL_IMAGE_TRANSFER_ENABLED", "true")];
        assert!(
            Config::from_lookup(env(&img))
                .unwrap()
                .external_image_transfer_enabled
        );
        let bad = [("UNFOLDING_EXTERNAL_IMAGE_TRANSFER_ENABLED", "yes")];
        assert!(Config::from_lookup(env(&bad)).is_err());
    }

    #[test]
    fn document_intake_is_off_without_cap_and_retention_defaults_to_14_days() {
        let off = Config::from_lookup(env(&[])).unwrap();
        assert!(!off.document_upload_enabled && off.document_max_bytes.is_none());
        assert_eq!(off.document_retention_days, 14);
        let pairs = [
            ("UNFOLDING_DOCUMENT_UPLOAD_ENABLED", "true"),
            ("UNFOLDING_DOCUMENT_MAX_BYTES", "1048576"),
        ];
        let on = Config::from_lookup(env(&pairs)).unwrap();
        assert!(on.document_upload_enabled);
        assert_eq!(on.document_max_bytes, Some(1_048_576));
        for (k, v) in [
            ("UNFOLDING_DOCUMENT_MAX_BYTES", "0"),
            ("UNFOLDING_DOCUMENT_MAX_BYTES", "big"),
            ("UNFOLDING_DOCUMENT_RETENTION_DAYS", "0"),
            ("UNFOLDING_DOCUMENT_UPLOAD_ENABLED", "yes"),
        ] {
            let error = Config::from_lookup(env(&[(k, v)])).unwrap_err();
            assert!(error.contains(k), "{error}");
        }
    }

    #[test]
    fn web_origin_must_be_a_bare_origin() {
        for bad in [
            "marker-a",
            "http://",
            "http://marker-b/path",
            "ftp://marker-c",
        ] {
            let error = Config::from_lookup(env(&[("UNFOLDING_WEB_ORIGIN", bad)])).unwrap_err();
            assert!(error.contains("UNFOLDING_WEB_ORIGIN"), "{error}");
            assert!(!error.contains("marker"), "input echoed: {error}");
        }
        let ok =
            Config::from_lookup(env(&[("UNFOLDING_WEB_ORIGIN", "https://app.example")])).unwrap();
        assert_eq!(ok.web_origin, "https://app.example");
    }

    #[test]
    fn web_origin_over_http_is_local_development_only() {
        for bad in [
            "http://app.example",
            "http://10.0.0.5:3000",
            "http://localhost.example",
            "http://[2001:db8::1]:3000",
        ] {
            let error = Config::from_lookup(env(&[("UNFOLDING_WEB_ORIGIN", bad)])).unwrap_err();
            assert!(error.contains("https://"), "{bad}: {error}");
        }
        for ok in [
            "http://127.0.0.1:3000",
            "http://127.0.0.2",
            "http://localhost:3000",
            "http://LOCALHOST",
            "http://[::1]:3000",
            "https://10.0.0.5",
        ] {
            let config = Config::from_lookup(env(&[("UNFOLDING_WEB_ORIGIN", ok)])).unwrap();
            assert_eq!(config.web_origin, ok);
        }
    }
}
