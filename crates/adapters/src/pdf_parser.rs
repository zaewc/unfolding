//! Text-PDF parser adapter on `lopdf` (#276). Design and the candidate comparison:
//! docs/architecture/document-ingestion.md ("PDF parser 구현 (#276)").
//!
//! The PDF is untrusted. Defence in depth, in this order:
//! 1. A byte pre-scan rejects object floods before any object is built.
//! 2. `lopdf` loads with a decompression cap (object/xref streams); page content
//!    streams are decoded through the `*_with_limit` APIs against one document-wide
//!    budget, so a flate bomb is stopped at the budget and never fully inflated.
//! 3. Page count (declared and actual), object count and a cooperative deadline are
//!    checked between steps.
//! 4. The parse runs on a blocking thread under `catch_unwind` and a wall-clock
//!    timeout, so a panic or an overlong parse cannot take the worker down.
//!
//! Remaining risk: a timed-out parse cannot be killed, so its thread runs on until
//! the next deadline check (page boundary) or until it finishes. Only a subprocess
//! with an OS memory/CPU limit removes that; see the doc for why it is not used yet.
//! Extracted text is personal data and never appears in an error, `Debug` or log.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use lopdf::content::{Content, Operation};
use lopdf::{Document, LoadOptions, Object};
use sha2::{Digest, Sha256};
use unfolding_domain::document_parse::{
    DocumentParser, DocumentSpan, LimitKind, PageCoverage, ParseConfig, ParseFailure, ParseOutcome,
    ParseWarning, ParsedDocument, ParsedPage,
};

/// Reported in `ParsedDocument::parser_version`; bump with the pinned crate.
pub const PARSER_VERSION: &str = "lopdf-0.47.0";

#[derive(Debug, Clone, Copy, Default)]
pub struct LopdfParser;

impl DocumentParser for LopdfParser {
    async fn parse(
        &self,
        bytes: Vec<u8>,
        config: ParseConfig,
    ) -> Result<ParseOutcome, ParseFailure> {
        self.parse_holding(bytes, config, ()).await
    }
}

impl LopdfParser {
    /// Like `parse`, but `hold` lives inside the blocking job: it is dropped when the
    /// thread ends, not when a timeout returns early. Use it for a concurrency permit.
    pub async fn parse_holding<H: Send + 'static>(
        &self,
        bytes: Vec<u8>,
        config: ParseConfig,
        hold: H,
    ) -> Result<ParseOutcome, ParseFailure> {
        let deadline = Instant::now() + config.limits.timeout;
        run_guarded(config.limits.timeout, move || {
            let _hold = hold;
            parse_blocking(&bytes, config, deadline)
        })
        .await
    }
}

/// Runs `job` on a blocking thread. A panic becomes `ParserFailed`, a timeout
/// becomes `RejectedLimit(Time)`; the caller is never unwound or left waiting.
async fn run_guarded<F>(timeout: Duration, job: F) -> Result<ParseOutcome, ParseFailure>
where
    F: FnOnce() -> Result<ParseOutcome, ParseFailure> + Send + 'static,
{
    let task = tokio::task::spawn_blocking(move || catch_unwind(AssertUnwindSafe(job)));
    match tokio::time::timeout(timeout, task).await {
        Err(_) => Err(ParseFailure::RejectedLimit(LimitKind::Time)),
        Ok(Err(_join)) => Err(ParseFailure::ParserFailed),
        // The payload may hold input fragments: dropped unread, never formatted.
        Ok(Ok(Err(_))) => Err(ParseFailure::ParserFailed),
        Ok(Ok(Ok(result))) => result,
    }
}

fn over(deadline: Instant) -> Result<(), ParseFailure> {
    if Instant::now() >= deadline {
        Err(ParseFailure::RejectedLimit(LimitKind::Time))
    } else {
        Ok(())
    }
}

fn limit_or_corrupt(e: &lopdf::Error) -> ParseFailure {
    match e {
        lopdf::Error::Decompress(lopdf::DecompressError::MemoryLimitExceeded { .. }) => {
            ParseFailure::RejectedLimit(LimitKind::DecompressedBytes)
        }
        lopdf::Error::Decryption(_) | lopdf::Error::AlreadyEncrypted => {
            ParseFailure::RejectedEncrypted
        }
        _ => ParseFailure::RejectedCorrupt,
    }
}

/// Counts `endobj` keywords without building anything. Compressed objects inside
/// object streams are not seen here; they are bounded by the decompression cap.
fn count_objects(bytes: &[u8]) -> u64 {
    bytes.windows(6).filter(|w| *w == b"endobj").count() as u64
}

/// Declared `/Count` of the page-tree root, if readable. A forged value is checked
/// against the limit even when the real tree is small.
fn declared_page_count(doc: &Document) -> Option<i64> {
    let pages = doc
        .catalog()
        .ok()?
        .get(b"Pages")
        .ok()?
        .as_reference()
        .ok()?;
    doc.get_dictionary(pages)
        .ok()?
        .get(b"Count")
        .ok()?
        .as_i64()
        .ok()
}

fn parse_blocking(
    bytes: &[u8],
    config: ParseConfig,
    deadline: Instant,
) -> Result<ParseOutcome, ParseFailure> {
    let limits = config.limits;
    if !bytes.starts_with(b"%PDF-") {
        return Err(ParseFailure::RejectedCorrupt);
    }
    if count_objects(bytes) > limits.max_objects {
        return Err(ParseFailure::RejectedLimit(LimitKind::Objects));
    }
    let budget = usize::try_from(limits.max_decompressed_bytes).unwrap_or(usize::MAX);
    let options = LoadOptions {
        max_decompressed_size: Some(budget),
        ..LoadOptions::default()
    };
    let doc = Document::load_mem_with_options(bytes, options).map_err(|e| limit_or_corrupt(&e))?;
    over(deadline)?;
    if doc.is_encrypted() {
        return Err(ParseFailure::RejectedEncrypted);
    }
    if doc.objects.len() as u64 > limits.max_objects {
        return Err(ParseFailure::RejectedLimit(LimitKind::Objects));
    }
    let max_pages = i64::from(limits.max_pages);
    if declared_page_count(&doc).is_some_and(|n| n > max_pages) {
        return Err(ParseFailure::RejectedLimit(LimitKind::Pages));
    }
    let page_map = doc.get_pages();
    if page_map.len() as i64 > max_pages {
        return Err(ParseFailure::RejectedLimit(LimitKind::Pages));
    }
    if page_map.is_empty() {
        return Err(ParseFailure::RejectedCorrupt);
    }

    let mut remaining = budget;
    let mut pages = Vec::new();
    let mut missing = Vec::new();
    let mut read_ok = 0usize;
    for (index, (&number, &id)) in page_map.iter().enumerate() {
        over(deadline)?;
        let page_index = index as u32;
        let content = match doc.get_page_content_with_limit(id, remaining) {
            Ok(c) => c,
            Err(e) if is_budget(&e) => {
                return Err(ParseFailure::RejectedLimit(LimitKind::DecompressedBytes));
            }
            Err(_) => {
                missing.push(page_index);
                continue;
            }
        };
        remaining = remaining.saturating_sub(content.len());
        let raw = match doc.extract_text_with_limit(&[number], budget) {
            Ok(t) => t,
            Err(e) if is_budget(&e) => {
                return Err(ParseFailure::RejectedLimit(LimitKind::DecompressedBytes));
            }
            Err(_) => {
                missing.push(page_index);
                continue;
            }
        };
        read_ok += 1;
        let text = normalize(&raw);
        let text_chars = text.chars().filter(|c| !c.is_whitespace()).count();
        if text_chars < config.min_page_chars {
            missing.push(page_index);
            continue;
        }
        let mut warnings = Vec::new();
        if Content::decode(&content).is_ok_and(|c| columns_suspected(&c.operations)) {
            warnings.push(ParseWarning::ReadingOrderSuspected);
        }
        pages.push(ParsedPage {
            page_index,
            spans: spans_of(page_index, &text),
            text,
            coverage: PageCoverage {
                text_chars,
                has_text: true,
            },
            warnings,
        });
    }

    let mut doc_warnings = Vec::new();
    let recovered = doc.xref_recovery.is_some();
    if recovered {
        doc_warnings.push(ParseWarning::StructureRecovered);
    }
    if read_ok == 0 || (pages.is_empty() && recovered) {
        // Nothing could be read, or the structure was rebuilt and still yielded no
        // text: a damaged file must not be reported as a scan.
        return Err(ParseFailure::RejectedCorrupt);
    }
    if pages.is_empty() {
        return Err(ParseFailure::UnsupportedScanned);
    }
    let document = ParsedDocument {
        parser_version: PARSER_VERSION.to_string(),
        page_count: page_map.len() as u32,
        pages,
        warnings: doc_warnings,
    };
    Ok(if missing.is_empty() {
        ParseOutcome::Parsed(document)
    } else {
        ParseOutcome::Partial {
            document,
            missing_pages: missing,
        }
    })
}

fn is_budget(e: &lopdf::Error) -> bool {
    matches!(
        e,
        lopdf::Error::Decompress(lopdf::DecompressError::MemoryLimitExceeded { .. })
    )
}

/// Drops control characters, trims line ends and surrounding blank lines. Never
/// reorders or merges lines.
pub(crate) fn normalize(raw: &str) -> String {
    let cleaned: String = raw
        .replace("\r\n", "\n")
        .chars()
        .map(|c| if c == '\t' || c == '\r' { ' ' } else { c })
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    let lines: Vec<&str> = cleaned.split('\n').map(str::trim_end).collect();
    lines.join("\n").trim_matches('\n').trim_start().to_string()
}

/// One span per non-empty line. Offsets count characters of `text`.
pub(crate) fn spans_of(page_index: u32, text: &str) -> Vec<DocumentSpan> {
    let mut spans = Vec::new();
    let mut offset = 0usize;
    for line in text.split('\n') {
        let len = line.chars().count();
        if line.chars().any(|c| !c.is_whitespace()) {
            let hash = hex(&Sha256::digest(line.as_bytes()));
            if let Some(span) = DocumentSpan::new(page_index, offset, offset + len, hash) {
                spans.push(span);
            }
        }
        offset += len + 1;
    }
    spans
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Heuristic, position-only: text shown in content-stream order whose line origin
/// jumps up and far to the right after at least two lines looks like the start of a
/// second column. Tested on synthetic two-column input only; interleaved streams,
/// transformed coordinates (`cm`) and tables laid out column by column are not
/// covered. It only warns; the text order is never changed.
fn columns_suspected(ops: &[Operation]) -> bool {
    let num = |o: &Object| o.as_float().unwrap_or(0.0);
    let (mut x, mut y, mut lead) = (0.0f32, 0.0f32, 0.0f32);
    let mut points: Vec<(f32, f32)> = Vec::new();
    for op in ops {
        let a = &op.operands;
        match op.operator.as_str() {
            "BT" => (x, y) = (0.0, 0.0),
            "Tm" if a.len() == 6 => (x, y) = (num(&a[4]), num(&a[5])),
            "Td" if a.len() == 2 => (x, y) = (x + num(&a[0]), y + num(&a[1])),
            "TD" if a.len() == 2 => {
                lead = -num(&a[1]);
                (x, y) = (x + num(&a[0]), y + num(&a[1]));
            }
            "TL" if a.len() == 1 => lead = num(&a[0]),
            "T*" => y -= lead,
            "'" | "\"" => {
                y -= lead;
                points.push((x, y));
            }
            "Tj" | "TJ" => points.push((x, y)),
            _ => {}
        }
    }
    if points.len() < 4 {
        return false;
    }
    let (min_x, max_x) = points.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| {
        (lo.min(p.0), hi.max(p.0))
    });
    let gap = ((max_x - min_x) * 0.25).max(36.0);
    (2..points.len() - 1).any(|i| {
        let (p, q) = (points[i - 1], points[i]);
        q.1 > p.1 + 1.0 && q.0 > p.0 + gap && points[i + 1].0 < q.0 + gap
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use unfolding_domain::document_parse::ParseLimits;

    #[tokio::test]
    async fn panic_in_parser_becomes_stable_failure() {
        let r = run_guarded(Duration::from_secs(5), || {
            panic!("synthetic-secret-text must not surface")
        })
        .await;
        assert_eq!(r, Err(ParseFailure::ParserFailed));
        assert!(!format!("{r:?}").contains("synthetic-secret"));
    }

    #[tokio::test]
    async fn string_payload_panic_leaves_no_sentinel() {
        let sentinel = "sentinel-owned-payload-9f3a";
        let r = run_guarded(Duration::from_secs(5), move || {
            std::panic::panic_any(format!("lopdf failed near {sentinel}"))
        })
        .await;
        assert_eq!(r, Err(ParseFailure::ParserFailed));
        assert!(!format!("{r:?}").contains(sentinel));
    }

    #[tokio::test]
    async fn overlong_parse_times_out_without_waiting() {
        let started = Instant::now();
        let r = run_guarded(Duration::from_millis(50), || {
            std::thread::sleep(Duration::from_millis(600));
            Err(ParseFailure::RejectedCorrupt)
        })
        .await;
        assert_eq!(r, Err(ParseFailure::RejectedLimit(LimitKind::Time)));
        assert!(started.elapsed() < Duration::from_millis(400));
    }

    #[tokio::test]
    async fn hold_outlives_a_timed_out_parse() {
        // Dropping this takes 300ms, so the job is still running when the 50ms timeout fires.
        struct Slow(#[allow(dead_code)] std::sync::Arc<()>);
        impl Drop for Slow {
            fn drop(&mut self) {
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        let watch = std::sync::Arc::new(());
        let config = ParseConfig {
            limits: ParseLimits {
                max_pages: 10,
                max_decompressed_bytes: 1 << 20,
                timeout: Duration::from_millis(50),
                max_objects: 100,
            },
            min_page_chars: 10,
        };
        let r = LopdfParser
            .parse_holding(b"not a pdf".to_vec(), config, Slow(watch.clone()))
            .await;
        assert_eq!(r, Err(ParseFailure::RejectedLimit(LimitKind::Time)));
        assert_eq!(std::sync::Arc::strong_count(&watch), 2, "released early");
        let started = Instant::now();
        while std::sync::Arc::strong_count(&watch) > 1 {
            assert!(started.elapsed() < Duration::from_secs(5), "never released");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[test]
    fn normalize_keeps_order_and_drops_control_chars() {
        assert_eq!(normalize("\n  가나 \u{0}다\r\n라\t\n\n"), "가나 다\n라");
    }

    #[test]
    fn spans_use_character_offsets_and_skip_blank_lines() {
        let text = "가나\n\nabc";
        let spans = spans_of(2, text);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].slice(text), Some("가나"));
        assert_eq!((spans[1].char_start, spans[1].char_end), (4, 7));
        assert_eq!(spans[1].slice(text), Some("abc"));
        assert_eq!(spans[1].page_index, 2);
    }
}
