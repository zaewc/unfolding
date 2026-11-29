//! Envelope encryption for user credentials: AES-256-GCM (RustCrypto `aes-gcm`).
//!
//! A fresh 256-bit data key seals each credential; a master key, picked by id from
//! a keyring, wraps the data key. Master keys come from configuration by variable
//! name (see [`EnvelopeCipher::from_lookup`]) and never appear in `Debug` output,
//! errors or the database. Rotation: add the new key, make it primary, then
//! re-wrap stored rows (`credential_store::rewrap_all`); retire the old key after.

use std::collections::HashMap;
use std::fmt;

use aes_gcm::aead::{Aead, Generate, Key, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use unfolding_domain::credentials::{CredentialCipher, CredentialError, SealedCredential};

/// Comma-separated `key_id=base64(32 bytes)` pairs.
pub const KEYS_VAR: &str = "UNFOLDING_CREDENTIAL_KEYS";
/// Id of the key used for new credentials and rotation targets.
pub const PRIMARY_VAR: &str = "UNFOLDING_CREDENTIAL_PRIMARY_KEY_ID";

const NONCE_LEN: usize = 12;

struct MasterKey([u8; 32]);

impl fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MasterKey(<redacted>)")
    }
}

#[derive(Debug)]
pub struct EnvelopeCipher {
    primary: String,
    keys: HashMap<String, MasterKey>,
}

impl EnvelopeCipher {
    pub fn new(primary: &str, keys: Vec<(String, [u8; 32])>) -> Result<Self, String> {
        let keys: HashMap<_, _> = keys.into_iter().map(|(id, k)| (id, MasterKey(k))).collect();
        if !keys.contains_key(primary) {
            return Err(format!(
                "primary credential key `{primary}` is not in the keyring"
            ));
        }
        if keys.keys().any(|id| id.is_empty()) {
            return Err("credential key ids must not be empty".into());
        }
        Ok(Self {
            primary: primary.to_owned(),
            keys,
        })
    }

    /// Reads [`KEYS_VAR`] and [`PRIMARY_VAR`]. Error messages name variables, never values.
    pub fn from_lookup(
        lookup: impl Fn(&str) -> Result<String, std::env::VarError>,
    ) -> Result<Self, String> {
        let raw = lookup(KEYS_VAR).map_err(|_| format!("{KEYS_VAR} must be set"))?;
        let primary = lookup(PRIMARY_VAR).map_err(|_| format!("{PRIMARY_VAR} must be set"))?;
        let mut keys = Vec::new();
        for pair in raw.split(',').filter(|p| !p.is_empty()) {
            let (id, b64) = pair
                .split_once('=')
                .ok_or_else(|| format!("{KEYS_VAR} entries must look like id=base64key"))?;
            let bytes = STANDARD
                .decode(b64)
                .ok()
                .and_then(|b| <[u8; 32]>::try_from(b).ok())
                .ok_or_else(|| format!("{KEYS_VAR} key `{id}` must be 32 bytes of base64"))?;
            keys.push((id.to_owned(), bytes));
        }
        Self::new(&primary, keys)
    }

    fn master(&self, id: &str) -> Result<Aes256Gcm, CredentialError> {
        let key = self
            .keys
            .get(id)
            .ok_or_else(|| CredentialError::UnknownKey(id.to_owned()))?;
        Aes256Gcm::new_from_slice(&key.0).map_err(|_| CredentialError::Internal)
    }

    fn wrap(&self, key_id: &str, dek: &[u8], context: &[u8]) -> Result<Vec<u8>, CredentialError> {
        encrypt(&self.master(key_id)?, dek, &wrap_aad(key_id, context))
    }
}

fn wrap_aad(key_id: &str, context: &[u8]) -> Vec<u8> {
    [b"unfolding/dek/v1:", key_id.as_bytes(), b":", context].concat()
}

fn data_aad(context: &[u8]) -> Vec<u8> {
    [b"unfolding/credential/v1:", context].concat()
}

/// Output is `nonce || ciphertext+tag`; the nonce is random per call.
fn encrypt(cipher: &Aes256Gcm, msg: &[u8], aad: &[u8]) -> Result<Vec<u8>, CredentialError> {
    let nonce = Nonce::generate();
    let sealed = cipher
        .encrypt(&nonce, Payload { msg, aad })
        .map_err(|_| CredentialError::Internal)?;
    Ok([nonce.as_slice(), &sealed].concat())
}

fn decrypt(cipher: &Aes256Gcm, blob: &[u8], aad: &[u8]) -> Result<Vec<u8>, CredentialError> {
    if blob.len() < NONCE_LEN {
        return Err(CredentialError::Unauthentic);
    }
    let (nonce, ct) = blob.split_at(NONCE_LEN);
    let nonce = Nonce::try_from(nonce).map_err(|_| CredentialError::Unauthentic)?;
    cipher
        .decrypt(&nonce, Payload { msg: ct, aad })
        .map_err(|_| CredentialError::Unauthentic)
}

impl CredentialCipher for EnvelopeCipher {
    fn primary_key_id(&self) -> &str {
        &self.primary
    }

    fn seal(&self, plaintext: &[u8], context: &[u8]) -> Result<SealedCredential, CredentialError> {
        let dek = Key::<Aes256Gcm>::generate();
        let ciphertext = encrypt(&Aes256Gcm::new(&dek), plaintext, &data_aad(context))?;
        let wrapped_key = self.wrap(&self.primary, dek.as_slice(), context)?;
        Ok(SealedCredential {
            key_id: self.primary.clone(),
            wrapped_key,
            ciphertext,
        })
    }

    fn open(&self, sealed: &SealedCredential, context: &[u8]) -> Result<Vec<u8>, CredentialError> {
        let master = self.master(&sealed.key_id)?;
        let dek = decrypt(
            &master,
            &sealed.wrapped_key,
            &wrap_aad(&sealed.key_id, context),
        )?;
        let data = Aes256Gcm::new_from_slice(&dek).map_err(|_| CredentialError::Unauthentic)?;
        decrypt(&data, &sealed.ciphertext, &data_aad(context))
    }

    fn rewrap(
        &self,
        sealed: &SealedCredential,
        context: &[u8],
    ) -> Result<SealedCredential, CredentialError> {
        let master = self.master(&sealed.key_id)?;
        let dek = decrypt(
            &master,
            &sealed.wrapped_key,
            &wrap_aad(&sealed.key_id, context),
        )?;
        Ok(SealedCredential {
            key_id: self.primary.clone(),
            wrapped_key: self.wrap(&self.primary, &dek, context)?,
            ciphertext: sealed.ciphertext.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &[u8] = b"gho_test_token_0123456789";
    const CTX: &[u8] = b"user-1";

    fn key() -> [u8; 32] {
        <[u8; 32]>::try_from(Key::<Aes256Gcm>::generate().as_slice()).unwrap()
    }

    fn cipher(primary: &str, ids: &[(&str, [u8; 32])]) -> EnvelopeCipher {
        EnvelopeCipher::new(
            primary,
            ids.iter().map(|(i, k)| ((*i).to_owned(), *k)).collect(),
        )
        .unwrap()
    }

    fn contains(hay: &[u8], needle: &[u8]) -> bool {
        hay.windows(needle.len()).any(|w| w == needle)
    }

    #[test]
    fn round_trip_and_ciphertext_hides_plaintext() {
        let c = cipher("k1", &[("k1", key())]);
        let sealed = c.seal(TOKEN, CTX).unwrap();
        assert_eq!(c.open(&sealed, CTX).unwrap(), TOKEN);
        for part in [&sealed.ciphertext, &sealed.wrapped_key] {
            assert!(!contains(part, TOKEN));
        }
        assert!(!format!("{sealed:?}").contains("gho_"));
        assert!(!format!("{c:?}").contains("gho_"));
        assert_ne!(sealed.ciphertext, c.seal(TOKEN, CTX).unwrap().ciphertext);
    }

    #[test]
    fn wrong_key_wrong_context_and_tampering_fail() {
        let c = cipher("k1", &[("k1", key())]);
        let sealed = c.seal(TOKEN, CTX).unwrap();
        let other = cipher("k1", &[("k1", key())]);
        assert_eq!(other.open(&sealed, CTX), Err(CredentialError::Unauthentic));
        assert_eq!(
            c.open(&sealed, b"user-2"),
            Err(CredentialError::Unauthentic)
        );
        let mut bad = sealed.clone();
        *bad.ciphertext.last_mut().unwrap() ^= 1;
        assert_eq!(c.open(&bad, CTX), Err(CredentialError::Unauthentic));
        let mut bad = sealed.clone();
        bad.wrapped_key[NONCE_LEN] ^= 1;
        assert_eq!(c.open(&bad, CTX), Err(CredentialError::Unauthentic));
        let mut bad = sealed;
        bad.key_id = "gone".into();
        assert_eq!(
            c.open(&bad, CTX),
            Err(CredentialError::UnknownKey("gone".into()))
        );
    }

    #[test]
    fn rotation_rewraps_without_touching_ciphertext() {
        let (k1, k2) = (key(), key());
        let old = cipher("k1", &[("k1", k1)]);
        let sealed = old.seal(TOKEN, CTX).unwrap();
        let rotated = cipher("k2", &[("k1", k1), ("k2", k2)]);
        assert_eq!(rotated.open(&sealed, CTX).unwrap(), TOKEN);
        let moved = rotated.rewrap(&sealed, CTX).unwrap();
        assert_eq!(moved.key_id, "k2");
        assert_eq!(moved.ciphertext, sealed.ciphertext);
        // k1 retired: the re-wrapped credential opens with k2 alone.
        let only_new = cipher("k2", &[("k2", k2)]);
        assert_eq!(only_new.open(&moved, CTX).unwrap(), TOKEN);
        assert!(only_new.open(&sealed, CTX).is_err());
    }

    #[test]
    fn keyring_comes_from_named_variables_and_hides_values() {
        let b64 = STANDARD.encode(key());
        let keys = format!("k1={b64}");
        let lookup = |name: &str| match name {
            KEYS_VAR => Ok(keys.clone()),
            PRIMARY_VAR => Ok("k1".to_owned()),
            _ => Err(std::env::VarError::NotPresent),
        };
        let c = EnvelopeCipher::from_lookup(lookup).unwrap();
        assert!(!format!("{c:?}").contains(&b64));
        let err = EnvelopeCipher::from_lookup(|n| match n {
            KEYS_VAR => Ok("k1=c2hvcnQ=".into()),
            _ => Ok("k1".into()),
        })
        .unwrap_err();
        assert!(err.contains("32 bytes") && !err.contains("c2hvcnQ"));
        assert!(EnvelopeCipher::from_lookup(|_| Err(std::env::VarError::NotPresent)).is_err());
    }
}
