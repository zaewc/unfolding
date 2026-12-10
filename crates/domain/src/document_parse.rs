//! Document parsing contract (#276). Design:
//! docs/architecture/document-ingestion.md ("입력 검증·문서 버전 계약 (#179)").
//!
//! Bytes in, a [`ParsedDocument`] or a stable failure state out. The input is
//! untrusted and the extracted text is personal data: nothing here prints text in
//! `Debug`, `Display` or error values. Page references are `page_index` plus a
//! character range; reading order is never corrected, only flagged with warnings.

use std::fmt;
use std::future::Future;
use std::time::Duration;

/// Resource limits for one parse. There is deliberately no `Default`: the
/// production values are an owner decision (#178), so the caller must choose them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseLimits {
    pub max_pages: u32,
    /// Total decompressed bytes of all page content streams of one document.
    pub max_decompressed_bytes: u64,
    /// Wall-clock budget for the whole parse.
    pub timeout: Duration,
    pub max_objects: u64,
}

/// Limits plus the coverage threshold. Like the limits, the threshold has no default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseConfig {
    pub limits: ParseLimits,
    /// A page counts as text only if it has at least this many non-whitespace
    /// characters; below that it is treated as image-only (only `OcrParser` reads it).
    pub min_page_chars: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitKind {
    Pages,
    DecompressedBytes,
    Objects,
    Time,
}

impl LimitKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pages => "pages",
            Self::DecompressedBytes => "decompressed_bytes",
            Self::Objects => "objects",
            Self::Time => "time",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseWarning {
    /// Text positions suggest columns whose order may not match reading order.
    ReadingOrderSuspected,
    /// The file structure was damaged and rebuilt by the parser.
    StructureRecovered,
    /// 이미지에서 OCR로 읽은 쪽이다. 글자가 틀릴 수 있다.
    OcrText,
}

impl ParseWarning {
    pub fn code(self) -> &'static str {
        match self {
            Self::ReadingOrderSuspected => "reading_order_suspected",
            Self::StructureRecovered => "structure_recovered",
            Self::OcrText => "ocr_text",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageCoverage {
    pub text_chars: usize,
    pub has_text: bool,
}

/// A character range of one page's text. `char_start..char_end` counts Unicode
/// scalar values (not bytes) in `ParsedPage::text`; `text_hash` is the lowercase
/// hex SHA-256 of that slice, so a span can be checked against its page later.
#[derive(Clone, PartialEq, Eq)]
pub struct DocumentSpan {
    pub page_index: u32,
    pub char_start: usize,
    pub char_end: usize,
    pub text_hash: String,
}

impl DocumentSpan {
    /// Returns `None` for an empty/inverted range or a hash that is not 64 hex digits.
    pub fn new(
        page_index: u32,
        char_start: usize,
        char_end: usize,
        text_hash: String,
    ) -> Option<Self> {
        let hash_ok = text_hash.len() == 64
            && text_hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        (char_start < char_end && hash_ok).then_some(Self {
            page_index,
            char_start,
            char_end,
            text_hash,
        })
    }

    /// The slice of `page_text` this span covers, or `None` if it is out of range.
    pub fn slice<'a>(&self, page_text: &'a str) -> Option<&'a str> {
        let bounds = page_text
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(page_text.len()));
        let start = bounds.clone().nth(self.char_start)?;
        let end = bounds.clone().nth(self.char_end)?;
        page_text.get(start..end)
    }
}

impl fmt::Debug for DocumentSpan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DocumentSpan")
            .field("page_index", &self.page_index)
            .field("char_start", &self.char_start)
            .field("char_end", &self.char_end)
            .field("text_hash", &"<redacted>")
            .finish()
    }
}

#[derive(Clone, PartialEq)]
pub struct ParsedPage {
    /// Zero-based.
    pub page_index: u32,
    pub text: String,
    pub spans: Vec<DocumentSpan>,
    pub coverage: PageCoverage,
    pub warnings: Vec<ParseWarning>,
}

impl fmt::Debug for ParsedPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParsedPage")
            .field("page_index", &self.page_index)
            .field(
                "text",
                &format_args!("<redacted {} chars>", self.coverage.text_chars),
            )
            .field("spans", &self.spans.len())
            .field("coverage", &self.coverage)
            .field("warnings", &self.warnings)
            .finish()
    }
}

/// Pages that yielded text. `pages` omits image-only pages; for a `Partial`
/// outcome the missing indices are listed next to the document.
#[derive(Clone, PartialEq)]
pub struct ParsedDocument {
    pub parser_version: String,
    pub page_count: u32,
    pub pages: Vec<ParsedPage>,
    pub warnings: Vec<ParseWarning>,
}

impl fmt::Debug for ParsedDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParsedDocument")
            .field("parser_version", &self.parser_version)
            .field("page_count", &self.page_count)
            .field("pages", &self.pages)
            .field("warnings", &self.warnings)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParseOutcome {
    Parsed(ParsedDocument),
    /// Some pages had no text; `missing_pages` are their zero-based indices.
    Partial {
        document: ParsedDocument,
        missing_pages: Vec<u32>,
    },
}

impl ParseOutcome {
    pub fn state(&self) -> &'static str {
        match self {
            Self::Parsed(_) => "parsed",
            Self::Partial { .. } => "partial",
        }
    }

    pub fn document(&self) -> &ParsedDocument {
        match self {
            Self::Parsed(d) | Self::Partial { document: d, .. } => d,
        }
    }
}

/// Terminal failure states with stable codes (job state, API responses).
/// `rejected_type` belongs to intake (`document::IntakeState`), not to the parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseFailure {
    /// No page has enough text; the document is image-only and OCR read nothing.
    UnsupportedScanned,
    RejectedEncrypted,
    RejectedLimit(LimitKind),
    /// Not a readable PDF (damaged, truncated, empty page tree).
    RejectedCorrupt,
    /// The parser panicked or its worker failed; nothing about the input is implied.
    ParserFailed,
}

impl ParseFailure {
    pub fn code(self) -> &'static str {
        match self {
            Self::UnsupportedScanned => "unsupported_scanned",
            Self::RejectedEncrypted => "rejected_encrypted",
            Self::RejectedLimit(_) => "rejected_limit",
            Self::RejectedCorrupt => "rejected_corrupt",
            Self::ParserFailed => "parse_failed",
        }
    }

    pub fn limit_kind(self) -> Option<LimitKind> {
        match self {
            Self::RejectedLimit(kind) => Some(kind),
            _ => None,
        }
    }
}

impl fmt::Display for ParseFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for ParseFailure {}

/// Port: parse one document. Implementations run untrusted input without network
/// access, enforce `config.limits` and never panic into the caller.
pub trait DocumentParser {
    fn parse(
        &self,
        bytes: Vec<u8>,
        config: ParseConfig,
    ) -> impl Future<Output = Result<ParseOutcome, ParseFailure>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash() -> String {
        "a".repeat(64)
    }

    #[test]
    fn span_validates_range_and_hash() {
        assert!(DocumentSpan::new(0, 0, 1, hash()).is_some());
        assert!(DocumentSpan::new(0, 2, 2, hash()).is_none());
        assert!(DocumentSpan::new(0, 3, 2, hash()).is_none());
        assert!(DocumentSpan::new(0, 0, 1, "A".repeat(64)).is_none());
        assert!(DocumentSpan::new(0, 0, 1, "ab".into()).is_none());
    }

    #[test]
    fn span_slices_by_characters_not_bytes() {
        let text = "가나다 abc";
        let s = |a, b| DocumentSpan::new(0, a, b, hash()).unwrap();
        assert_eq!(s(0, 3).slice(text), Some("가나다"));
        assert_eq!(s(1, 2).slice(text), Some("나"));
        assert_eq!(s(4, 7).slice(text), Some("abc"));
        assert_eq!(s(4, 8).slice(text), None);
        assert_eq!(s(9, 10).slice(text), None);
    }

    #[test]
    fn debug_never_prints_text_or_hash() {
        let page = ParsedPage {
            page_index: 0,
            text: "비밀 이력 텍스트".into(),
            spans: vec![DocumentSpan::new(0, 0, 2, hash()).unwrap()],
            coverage: PageCoverage {
                text_chars: 7,
                has_text: true,
            },
            warnings: vec![],
        };
        let doc = ParsedDocument {
            parser_version: "x".into(),
            page_count: 1,
            pages: vec![page],
            warnings: vec![],
        };
        let out = ParseOutcome::Partial {
            document: doc,
            missing_pages: vec![1],
        };
        let shown = format!("{out:?}");
        assert!(!shown.contains("비밀") && !shown.contains(&hash()));
        assert!(shown.contains("redacted"));
    }

    #[test]
    fn failure_codes_are_stable() {
        let all = [
            (ParseFailure::UnsupportedScanned, "unsupported_scanned"),
            (ParseFailure::RejectedEncrypted, "rejected_encrypted"),
            (
                ParseFailure::RejectedLimit(LimitKind::Time),
                "rejected_limit",
            ),
            (ParseFailure::RejectedCorrupt, "rejected_corrupt"),
            (ParseFailure::ParserFailed, "parse_failed"),
        ];
        for (f, code) in all {
            assert_eq!(f.code(), code);
            assert_eq!(f.to_string(), code);
        }
        assert_eq!(
            ParseFailure::RejectedLimit(LimitKind::Pages).limit_kind(),
            Some(LimitKind::Pages)
        );
    }
}
