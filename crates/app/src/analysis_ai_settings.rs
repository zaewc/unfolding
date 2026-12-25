//! Provider settings for the AI stages of `analysis_initial` (#609).
//!
//! All five variables or none: a half-configured provider refuses to start, and an error
//! names variables only, never a value. The prices have no default because a wrong one
//! would silently break the budget (`ai::budget`). `interpretation` builds the provider
//! only while external transfer is switched on. Nothing registers the job yet.

use std::env::VarError;
use std::sync::Arc;
use std::time::Duration;

use unfolding_adapters::ai::{JEB_URL, Jeb};
use unfolding_adapters::github_oauth::http_client;
use unfolding_domain::ai::Pricing;
use unfolding_domain::ai::budget::Limits;
use unfolding_domain::analysis::interpretation::{mapper, summary};
use unfolding_domain::consent::Gate;
use unfolding_domain::credentials::CredentialCipher;

use crate::analysis_interpretation::Interpretation;
use crate::config::Secret;

const TOKEN: &str = "UNFOLDING_JEB_TOKEN";
const MODEL: &str = "UNFOLDING_JEB_MODEL";
const INPUT: &str = "UNFOLDING_JEB_INPUT_CREDITS";
const CACHED_INPUT: &str = "UNFOLDING_JEB_CACHED_INPUT_CREDITS";
const OUTPUT: &str = "UNFOLDING_JEB_OUTPUT_CREDITS";

/// Budget lane of the platform trial account. Constant, so that replacing the token does
/// not open a fresh daily budget: the provider counts per account and service, not per key.
const ACCOUNT: &str = "jeb-platform";
const SERVICE: &str = "llm";

/// Largest accepted price, credits per million tokens. Only a bound: a price that is too low
/// passes and makes the budget count too little.
const MAX_CREDITS: u64 = 1_000_000;

#[derive(Debug)]
pub struct JebSettings {
    token: Secret,
    model: String,
    pricing: Pricing,
}

impl JebSettings {
    pub fn from_env() -> Result<Option<Self>, String> {
        Self::from_lookup(|name| std::env::var(name))
    }

    /// `None` when no variable is set; an empty value counts as not set.
    pub fn from_lookup(
        lookup: impl Fn(&str) -> Result<String, VarError>,
    ) -> Result<Option<Self>, String> {
        let names = [TOKEN, MODEL, INPUT, CACHED_INPUT, OUTPUT];
        let mut values = Vec::new();
        let mut missing = Vec::new();
        for name in names {
            match lookup(name) {
                Ok(value) if !value.is_empty() => values.push(value),
                Ok(_) | Err(VarError::NotPresent) => missing.push(name),
                Err(_) => return Err(format!("{name} must be valid Unicode")),
            }
        }
        if missing.len() == names.len() {
            return Ok(None);
        }
        let Ok([token, model, input, cached_input, output]) = <[String; 5]>::try_from(values)
        else {
            return Err(format!("missing {}", missing.join(", ")));
        };
        for (name, value) in [(TOKEN, &token), (MODEL, &model)] {
            // The token becomes a header value; whitespace is a copy mistake in either.
            if !value.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(format!("{name} must be printable ASCII without spaces"));
            }
        }
        let credits = |name: &str, value: String| {
            value
                .parse::<u64>()
                .ok()
                .filter(|n| (1..=MAX_CREDITS).contains(n))
                .ok_or(format!("{name} must be 1 to {MAX_CREDITS}"))
        };
        Ok(Some(Self {
            token: Secret::new(token),
            model,
            pricing: Pricing {
                input: credits(INPUT, input)?,
                cached_input: credits(CACHED_INPUT, cached_input)?,
                output: credits(OUTPUT, output)?,
            },
        }))
    }

    /// The AI stages, or `None` while external transfer is off: then no provider exists and
    /// the job publishes without AI.
    ///
    /// The stage limits are the ones the golden-set evaluation ran with
    /// (`crates/adapters/tests/golden_feature_map.rs`), so results stay comparable.
    pub fn interpretation(
        &self,
        gate: Gate,
        limits: Limits,
        cipher: Arc<dyn CredentialCipher>,
    ) -> Result<Option<Interpretation<Jeb>>, String> {
        if !gate.external_ai_enabled {
            return Ok(None);
        }
        // `Jeb` sets each request's own timeout, which replaces this client's 10 seconds.
        let http = http_client().map_err(|_| "could not build the AI provider client")?;
        let timeout = Duration::from_secs(180);
        let mapper = mapper::Settings {
            model: self.model.clone(),
            max_tokens: 8_000,
            enable_thinking: false,
            timeout,
            max_input_bytes: 100_000,
        };
        Ok(Some(Interpretation {
            provider: Jeb::new(http, JEB_URL, self.token.expose()),
            gate,
            cipher,
            account: ACCOUNT.into(),
            service: SERVICE.into(),
            pricing: self.pricing,
            limits,
            summary: summary::Settings {
                model: self.model.clone(),
                max_tokens: 4_000,
                enable_thinking: false,
                timeout,
                max_batch_bytes: 50_000,
                max_batch_items: 20,
                max_batches: 50,
            },
            technology: mapper.clone(),
            mapper,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unfolding_adapters::credential_cipher::EnvelopeCipher;

    const SECRET: &str = "synthetic-token";
    const ALL: [(&str, &str); 5] = [
        (TOKEN, SECRET),
        (MODEL, "flash-next"),
        (INPUT, "1000"),
        (CACHED_INPUT, "100"),
        (OUTPUT, "30000"),
    ];

    fn load(pairs: &[(&str, &str)]) -> Result<Option<JebSettings>, String> {
        JebSettings::from_lookup(|name| {
            pairs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (*v).to_owned())
                .ok_or(VarError::NotPresent)
        })
    }

    fn with(name: &str, value: &'static str) -> Vec<(&'static str, &'static str)> {
        ALL.iter()
            .map(|(n, v)| (*n, if *n == name { value } else { *v }))
            .collect()
    }

    #[test]
    fn all_or_nothing() {
        assert!(load(&[]).unwrap().is_none());
        assert!(load(&[(TOKEN, "")]).unwrap().is_none());
        let settings = load(&ALL).unwrap().unwrap();
        assert_eq!(settings.model, "flash-next");
        let Pricing {
            input,
            cached_input,
            output,
        } = settings.pricing;
        assert_eq!((input, cached_input, output), (1_000, 100, 30_000));
        assert!(!format!("{settings:?}").contains(SECRET));
        for (name, _) in ALL {
            // Missing and empty are the same mistake.
            let without: Vec<_> = ALL.into_iter().filter(|(n, _)| *n != name).collect();
            for pairs in [without, with(name, "")] {
                assert_eq!(load(&pairs).unwrap_err(), format!("missing {name}"));
            }
        }
    }

    #[test]
    fn a_bad_value_is_refused_without_repeating_it() {
        for (name, bad) in [
            (TOKEN, "bad-secret\n"),
            (TOKEN, "bad secret"),
            (MODEL, "bad model"),
            (INPUT, "0.001"),
            (CACHED_INPUT, "-77"),
            (OUTPUT, "1000001"),
        ] {
            let error = load(&with(name, bad)).unwrap_err();
            assert!(error.starts_with(name), "{error}");
            assert!(!error.contains(bad) && !error.contains(SECRET), "{error}");
        }
        // Not in the loop: the message's own range contains a "0".
        assert!(load(&with(INPUT, "0")).is_err());
    }

    #[test]
    fn no_provider_is_built_while_external_transfer_is_off() {
        let settings = load(&ALL).unwrap().unwrap();
        let build = |external_ai_enabled| {
            let cipher = EnvelopeCipher::new("k1", vec![("k1".to_owned(), [7; 32])]).unwrap();
            let gate = Gate {
                external_ai_enabled,
                external_image_enabled: false,
            };
            let limits = Limits {
                daily_micro_credits: 1,
                concurrent_calls: 1,
                margin_percent: 0,
                user_daily_micro_credits: Some(1),
            };
            settings
                .interpretation(gate, limits, Arc::new(cipher))
                .unwrap()
        };
        assert!(build(false).is_none());
        let on = build(true).unwrap();
        assert_eq!(
            (on.account.as_str(), on.service.as_str()),
            (ACCOUNT, SERVICE)
        );
        assert_eq!(on.limits.user_daily_micro_credits, Some(1));
        for model in [&on.summary.model, &on.mapper.model, &on.technology.model] {
            assert_eq!(model, "flash-next");
        }
    }
}
