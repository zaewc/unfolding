//! Port for sealing user credentials (for example a GitHub token) before storage.
//!
//! Envelope scheme: every credential gets its own data key; the data key is
//! wrapped by a master key identified by `key_id`. Rotating the master key means
//! re-wrapping data keys, never re-encrypting credentials or touching plaintext
//! outside the cipher. Implementations must use an authenticated cipher.

use std::fmt;

/// A credential as stored: no plaintext, safe to put in a database row.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedCredential {
    /// Master key that wrapped `wrapped_key`.
    pub key_id: String,
    pub wrapped_key: Vec<u8>,
    pub ciphertext: Vec<u8>,
}

impl fmt::Debug for SealedCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SealedCredential")
            .field("key_id", &self.key_id)
            .field("wrapped_key", &"<redacted>")
            .field("ciphertext", &"<redacted>")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CredentialError {
    /// The master key named by the sealed credential is not configured.
    UnknownKey(String),
    /// Wrong key, wrong context or tampered data. Deliberately not more specific.
    Unauthentic,
    /// Randomness or key material failure.
    Internal,
}

impl fmt::Display for CredentialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownKey(id) => write!(f, "unknown credential master key `{id}`"),
            Self::Unauthentic => f.write_str("credential failed authentication"),
            Self::Internal => f.write_str("credential cipher failure"),
        }
    }
}

impl std::error::Error for CredentialError {}

pub trait CredentialCipher: Send + Sync {
    /// Id of the master key new credentials are sealed with.
    fn primary_key_id(&self) -> &str;

    /// Seals `plaintext`, binding it to `context` (for example the owning user id)
    /// so a row copied to another owner no longer opens.
    fn seal(&self, plaintext: &[u8], context: &[u8]) -> Result<SealedCredential, CredentialError>;

    fn open(&self, sealed: &SealedCredential, context: &[u8]) -> Result<Vec<u8>, CredentialError>;

    /// Re-wraps the data key under the primary master key. The ciphertext is unchanged.
    fn rewrap(
        &self,
        sealed: &SealedCredential,
        context: &[u8],
    ) -> Result<SealedCredential, CredentialError>;
}
