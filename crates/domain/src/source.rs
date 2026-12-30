//! Commit-pinned source collection contract (#33).
//!
//! The domain owns the request, limits and failure statuses; adapters fetch and
//! extract. Archive content is untrusted input. The installation token is passed
//! by the caller and must never appear in logs, errors or `Debug` output.

use std::fmt;
use std::future::Future;

/// Short-lived GitHub App installation token. `Debug` is redacted.
pub struct InstallationToken(String);

impl InstallationToken {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for InstallationToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InstallationToken(<redacted>)")
    }
}

/// A repository pinned to one commit. Fields are validated so they are safe to
/// place in a URL path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitRef {
    owner: String,
    repo: String,
    sha: String,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// `owner/name` for display, or `None` when a part is not a valid GitHub name. Both parts
/// are untrusted provider input.
pub fn repository_display_name(owner: &str, repo: &str) -> Option<String> {
    (valid_name(owner) && valid_name(repo)).then(|| format!("{owner}/{repo}"))
}

impl CommitRef {
    /// `sha` must be a full lowercase hex object id (40 or 64 characters).
    pub fn new(owner: &str, repo: &str, sha: &str) -> Option<Self> {
        let sha_ok = matches!(sha.len(), 40 | 64)
            && sha
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        (valid_name(owner) && valid_name(repo) && sha_ok).then(|| Self {
            owner: owner.into(),
            repo: repo.into(),
            sha: sha.into(),
        })
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn repo(&self) -> &str {
        &self.repo
    }

    pub fn sha(&self) -> &str {
        &self.sha
    }
}

/// Limits applied before and during collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceLimits {
    /// Compressed archive download size.
    pub max_archive_bytes: u64,
    /// Total bytes written to the workspace.
    pub max_extracted_bytes: u64,
    /// Largest single file.
    pub max_file_bytes: u64,
    /// Archive entries of any kind (bounds work on header-only bombs).
    pub max_entries: usize,
    /// Path components below the archive root.
    pub max_depth: usize,
}

impl Default for SourceLimits {
    fn default() -> Self {
        Self {
            max_archive_bytes: 64 * 1024 * 1024,
            max_extracted_bytes: 256 * 1024 * 1024,
            max_file_bytes: 16 * 1024 * 1024,
            max_entries: 20_000,
            max_depth: 32,
        }
    }
}

/// Why the download failed. Never carries token or response body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchError {
    Unauthorized,
    NotFound,
    TooLarge,
    Unavailable,
}

/// Port: download the archive bytes of one commit, reading at most `max_bytes`.
pub trait CommitArchiveSource {
    fn fetch(
        &self,
        commit: &CommitRef,
        token: &InstallationToken,
        max_bytes: u64,
    ) -> impl Future<Output = Result<Vec<u8>, FetchError>> + Send;
}

/// Terminal failure status of a collection attempt (stable codes for job state).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFailure {
    AccessDenied,
    CommitNotFound,
    ProviderUnavailable,
    ArchiveTooLarge,
    ExtractedTooLarge,
    FileTooLarge,
    TooManyEntries,
    PathTooDeep,
    UnsafePath,
    NameCollision,
    CorruptArchive,
    WorkspaceIo,
}

impl SourceFailure {
    pub fn code(self) -> &'static str {
        match self {
            Self::AccessDenied => "source_access_denied",
            Self::CommitNotFound => "source_commit_not_found",
            Self::ProviderUnavailable => "source_provider_unavailable",
            Self::ArchiveTooLarge => "source_archive_too_large",
            Self::ExtractedTooLarge => "source_extracted_too_large",
            Self::FileTooLarge => "source_file_too_large",
            Self::TooManyEntries => "source_too_many_entries",
            Self::PathTooDeep => "source_path_too_deep",
            Self::UnsafePath => "source_unsafe_path",
            Self::NameCollision => "source_name_collision",
            Self::CorruptArchive => "source_corrupt_archive",
            Self::WorkspaceIo => "source_workspace_io",
        }
    }
}

impl From<FetchError> for SourceFailure {
    fn from(e: FetchError) -> Self {
        match e {
            FetchError::Unauthorized => Self::AccessDenied,
            FetchError::NotFound => Self::CommitNotFound,
            FetchError::TooLarge => Self::ArchiveTooLarge,
            FetchError::Unavailable => Self::ProviderUnavailable,
        }
    }
}

impl fmt::Display for SourceFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for SourceFailure {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_ref_rejects_url_injection() {
        let sha = "a".repeat(40);
        assert!(CommitRef::new("o", "r", &sha).is_some());
        assert!(CommitRef::new("o/x", "r", &sha).is_none());
        assert!(CommitRef::new("o", "..", &sha).is_none());
        assert!(CommitRef::new("o", "r", "main").is_none());
        assert!(CommitRef::new("o", "r", &"A".repeat(40)).is_none());
    }

    #[test]
    fn token_debug_is_redacted() {
        let t = InstallationToken::new("ghs_secret");
        assert!(!format!("{t:?}").contains("ghs_secret"));
    }
}
