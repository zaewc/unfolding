//! End-to-end checks on synthetic Korean resume PDFs (#302): real parser ->
//! minimal_text -> mask, the same pipeline the preview endpoint runs (#292).
//! The corpus is synthetic and small; no miss rate printed here is a guarantee.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use unfolding_adapters::pdf_parser::LopdfParser;
use unfolding_domain::document_parse::{DocumentParser, ParseConfig, ParseLimits, ParseWarning};
use unfolding_domain::profile::masking::{Identifiers, Kind, mask};
use unfolding_domain::profile::minimal::{Confidence, minimal_text};

fn config() -> ParseConfig {
    ParseConfig {
        limits: ParseLimits {
            max_pages: 500,
            max_decompressed_bytes: 8 << 20,
            timeout: Duration::from_secs(10),
            max_objects: 10_000,
        },
        min_page_chars: 10,
    }
}

/// A synthetic PII value: kind, the value without whitespace, distinctive fragments
/// that must not survive masking, and whether it sits in a kept (non-personal) section.
struct Item {
    kind: Kind,
    fragments: &'static [&'static str],
    kept: bool,
}

const fn item(kind: Kind, fragments: &'static [&'static str], kept: bool) -> Item {
    Item {
        kind,
        fragments,
        kept,
    }
}

struct Case {
    file: &'static str,
    items: Vec<Item>,
    /// Personal-block strings that must be gone after minimal_text.
    dropped: &'static [&'static str],
    /// Names that must be flagged as residual risk (honorific neighbours).
    warned_names: &'static [&'static str],
    columns: bool,
}

fn corpus() -> Vec<Case> {
    use Kind::*;
    vec![
        Case {
            file: "resume_ko_single_column.pdf",
            items: vec![
                item(Email, &["garam.han"], false),
                item(Email, &["dev.team"], true),
                item(Phone, &["010-0000-2001"], false),
                item(Phone, &["02-555-0142"], false),
                item(Phone, &["010-0000-2002"], true),
                item(ResidentId, &["910215", "2345678"], false),
                item(Url, &["garam-han"], false),
                item(Url, &["garam-synthetic"], true),
                item(CardOrAccount, &["200301"], true),
            ],
            dropped: &["한가람", "이력서", "인적사항"],
            warned_names: &["최민준", "윤서아"],
            columns: false,
        },
        Case {
            file: "resume_ko_two_column.pdf",
            items: vec![
                item(Email, &["doyun.seo"], false),
                item(Phone, &["010-0000-3001"], false),
                item(ResidentId, &["880707", "1456789"], false),
                item(Phone, &["02-555-0177"], true),
                item(Url, &["code.example.com"], true),
                item(CardOrAccount, &["300401"], true),
            ],
            dropped: &["서도윤", "인적사항"],
            warned_names: &["박지훈"],
            columns: true,
        },
        Case {
            file: "resume_ko_table.pdf",
            items: vec![
                item(Email, &["hajun.oh"], false),
                item(Phone, &["010-0000-4001"], false),
                item(ResidentId, &["950320", "1567890"], false),
                item(CardOrAccount, &["400501"], true),
            ],
            dropped: &["오하준", "인적사항"],
            warned_names: &["이수빈"],
            columns: false,
        },
        Case {
            file: "resume_ko_split_runs.pdf",
            items: vec![
                item(Phone, &["5001"], false),
                item(Phone, &["555-0188"], false),
                item(Email, &["narae.kang"], false),
                item(ResidentId, &["920910", "2678901"], false),
                item(Url, &["narae", "-kang/posts"], false),
                item(CardOrAccount, &["500601"], false),
                item(CardOrAccount, &["4111"], false),
                item(Email, &["narae.kang"], true),
                item(Phone, &["0000-5002"], true),
            ],
            dropped: &["강나래", "인적사항"],
            warned_names: &["정우진"],
            columns: false,
        },
    ]
}

async fn parse_text(file: &str) -> (String, bool) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/pdf")
        .join(file);
    let bytes = std::fs::read(path).expect("fixture");
    let outcome = tokio::time::timeout(Duration::from_secs(20), LopdfParser.parse(bytes, config()))
        .await
        .expect("parse hung")
        .expect("parsed");
    assert_eq!(outcome.state(), "parsed", "{file}");
    let doc = outcome.document();
    let columns = doc
        .pages
        .iter()
        .any(|p| p.warnings.contains(&ParseWarning::ReadingOrderSuspected));
    // Same join as the preview handler.
    let text = doc
        .pages
        .iter()
        .map(|p| p.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    (text, columns)
}

fn leaks(masked: &str, fragments: &[&str]) -> bool {
    fragments.iter().any(|f| masked.contains(f))
}

fn char_slice(text: &str, r: std::ops::Range<usize>) -> String {
    text.chars().skip(r.start).take(r.len()).collect()
}

#[tokio::test]
async fn kept_sections_are_masked_with_correct_counts() {
    for case in corpus() {
        let (text, columns) = parse_text(case.file).await;
        assert_eq!(columns, case.columns, "{}", case.file);
        let minimal = minimal_text(&text);
        assert_eq!(minimal.confidence, Confidence::High, "{}", case.file);
        let heads: Vec<String> = minimal
            .sections
            .iter()
            .map(|s| s.heading.replace(' ', ""))
            .collect();
        for h in ["경력", "프로젝트", "기술"] {
            assert!(
                heads.iter().any(|x| x == h),
                "{} heading {h}: {heads:?}",
                case.file
            );
        }
        for d in case.dropped {
            assert!(!minimal.text.contains(d), "{} kept {d}", case.file);
        }
        // Personal-block values never reach the masked payload.
        let masked = mask(&minimal.text, &Identifiers::default());
        let mut expected: BTreeMap<Kind, usize> = BTreeMap::new();
        for it in case.items.iter().filter(|i| i.kept) {
            *expected.entry(it.kind).or_insert(0) += 1;
            assert!(
                !leaks(&masked.text, it.fragments),
                "{} leaked {:?} in:\n{}",
                case.file,
                it.fragments,
                masked.text
            );
        }
        assert_eq!(masked.counts_by_kind, expected, "{}", case.file);
        for it in case.items.iter().filter(|i| !i.kept) {
            assert!(
                !leaks(&masked.text, it.fragments),
                "{} personal block leaked {:?}",
                case.file,
                it.fragments
            );
        }
        let warned: Vec<String> = masked
            .warnings
            .iter()
            .map(|w| char_slice(&minimal.text, w.range.clone()))
            .collect();
        for name in case.warned_names {
            assert!(
                warned.iter().any(|w| w == name),
                "{} no residual warning for {name}: {warned:?}",
                case.file
            );
        }
    }
}

/// The whole text, no minimal step: models the case where headings are not found.
/// Prints per-kind miss rates for the corpus (synthetic; not a guarantee).
#[tokio::test]
async fn full_text_masking_reports_per_kind_miss_rates() {
    let mut total: BTreeMap<&str, usize> = BTreeMap::new();
    let mut missed: BTreeMap<&str, usize> = BTreeMap::new();
    for case in corpus() {
        let (text, _) = parse_text(case.file).await;
        let masked = mask(&text, &Identifiers::default());
        let mut expected: BTreeMap<Kind, usize> = BTreeMap::new();
        for it in &case.items {
            *total.entry(it.kind.label()).or_insert(0) += 1;
            *expected.entry(it.kind).or_insert(0) += 1;
            if leaks(&masked.text, it.fragments) {
                *missed.entry(it.kind.label()).or_insert(0) += 1;
                println!(
                    "MISS {} {:?} ({})",
                    it.kind.label(),
                    it.fragments,
                    case.file
                );
            }
        }
        assert_eq!(masked.counts_by_kind, expected, "{}", case.file);
    }
    for (kind, n) in &total {
        let m = missed.get(kind).copied().unwrap_or(0);
        println!("miss rate {kind}: {m}/{n}");
    }
    assert!(missed.is_empty(), "misses: {missed:?}");
}
