//! Intake validation for uploaded documents (#257). Design:
//! docs/architecture/document-ingestion.md ("입력 검증·문서 버전 계약 (#179)").
//!
//! Only the cheap, parser-free checks live here: extension, declared MIME type and
//! the `%PDF-` magic must agree, and the size must be within the configured cap.
//! Page count, decompression and encryption checks belong to the parser stage.

use std::fmt;

/// The only supported kind in the first slice.
pub const PDF_MEDIA_TYPE: &str = "application/pdf";
const PDF_MAGIC: &[u8] = b"%PDF-";

/// Outcome of intake. Rejected documents are never stored, so only `Stored`
/// appears in the database; the rejections are stable response codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntakeState {
    RejectedType,
    RejectedLimit,
    Stored,
}

impl IntakeState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RejectedType => "rejected_type",
            Self::RejectedLimit => "rejected_limit",
            Self::Stored => "stored",
        }
    }
}

/// Checks the declared extension and MIME type (no body needed). The extension is
/// compared without its dot, case-insensitively; MIME parameters are ignored.
pub fn check_declared(extension: &str, content_type: &str) -> Result<(), IntakeState> {
    let mime = content_type.split(';').next().unwrap_or("").trim();
    if extension.eq_ignore_ascii_case("pdf") && mime.eq_ignore_ascii_case(PDF_MEDIA_TYPE) {
        Ok(())
    } else {
        Err(IntakeState::RejectedType)
    }
}

/// Checks the content against the declared type and the byte cap.
pub fn check_content(bytes: &[u8], max_bytes: u64) -> Result<(), IntakeState> {
    if bytes.len() as u64 > max_bytes {
        return Err(IntakeState::RejectedLimit);
    }
    if bytes.starts_with(PDF_MAGIC) {
        Ok(())
    } else {
        Err(IntakeState::RejectedType)
    }
}

/// Per-user cap on live (unexpired) stored documents (#509).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quota {
    pub max_documents: u32,
    pub max_bytes: u64,
}

impl Quota {
    /// No cap; for tests of other behaviour.
    pub const UNLIMITED: Self = Self {
        max_documents: u32::MAX,
        max_bytes: u64::MAX,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentError {
    /// Storage consent (C1) is not currently granted.
    ConsentRequired,
    /// Storing would pass the user's `Quota`; nothing was stored. Room frees up when
    /// the oldest live document expires, `retry_after_secs` from now.
    QuotaExceeded {
        retry_after_secs: u64,
    },
    Unavailable,
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ConsentRequired => "storage consent is not granted",
            Self::QuotaExceeded { .. } => "document quota reached",
            Self::Unavailable => "document store unavailable",
        })
    }
}

impl std::error::Error for DocumentError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_type_must_be_pdf_in_both_places() {
        assert!(check_declared("PDF", "application/pdf; charset=binary").is_ok());
        for (ext, mime) in [
            ("exe", "application/pdf"),
            ("pdf", "text/plain"),
            ("pdf", ""),
            ("", "application/pdf"),
        ] {
            assert_eq!(check_declared(ext, mime), Err(IntakeState::RejectedType));
        }
    }

    #[test]
    fn magic_and_size_are_checked() {
        assert!(check_content(b"%PDF-1.7 synthetic", 100).is_ok());
        assert_eq!(
            check_content(b"MZ synthetic", 100),
            Err(IntakeState::RejectedType)
        );
        assert_eq!(
            check_content(b" %PDF-1.7", 100),
            Err(IntakeState::RejectedType)
        );
        assert_eq!(
            check_content(b"%PDF-1.7 synthetic", 5),
            Err(IntakeState::RejectedLimit)
        );
    }
}
