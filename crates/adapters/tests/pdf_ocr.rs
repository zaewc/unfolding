//! #470 로컬 OCR. 기본 테스트는 Tesseract 없이 돈다. 인식 테스트는 설치가 필요해 무시된다.
//!
//! `UNFOLDING_TEST_TESSERACT=<실행 파일> UNFOLDING_TEST_TESSDATA=<kor·eng 데이터 폴더> \
//! cargo test -p unfolding-adapters --test pdf_ocr -- --ignored --nocapture`

use std::path::PathBuf;
use std::time::{Duration, Instant};

use unfolding_adapters::pdf_ocr::OcrParser;
use unfolding_adapters::pdf_parser::LopdfParser;
use unfolding_domain::document_parse::{
    DocumentParser, ParseConfig, ParseLimits, ParseOutcome, ParseWarning,
};
use unfolding_domain::profile::masking::{Identifiers, mask};
use unfolding_domain::profile::minimal::minimal_text;

fn fixture(name: &str) -> Vec<u8> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/pdf");
    std::fs::read(format!("{dir}/{name}.pdf")).expect("합성 PDF")
}

fn config() -> ParseConfig {
    ParseConfig {
        limits: ParseLimits {
            max_pages: 500,
            max_decompressed_bytes: 8 * 1024 * 1024,
            timeout: Duration::from_secs(30),
            max_objects: 10_000,
        },
        min_page_chars: 10,
    }
}

fn tesseract() -> OcrParser {
    OcrParser {
        command: Some(PathBuf::from(
            std::env::var("UNFOLDING_TEST_TESSERACT").expect("실행 파일"),
        )),
        tessdata: std::env::var("UNFOLDING_TEST_TESSDATA")
            .ok()
            .map(PathBuf::from),
    }
}

#[tokio::test]
async fn missing_engine_keeps_the_text_parser_result() {
    let parser = OcrParser {
        command: Some("unfolding-no-such-tesseract".into()),
        tessdata: None,
    };
    for name in [
        "d1_korean_single_column",
        "d3_image_only",
        "d4_mixed_text_and_image",
        "d6_encrypted",
    ] {
        assert_eq!(
            parser.parse(fixture(name), config()).await,
            LopdfParser.parse(fixture(name), config()).await,
            "{name}"
        );
    }
}

#[tokio::test]
#[ignore = "Tesseract가 필요하다. 모듈 문서 참고"]
async fn image_pages_are_read_by_tesseract() {
    let parser = tesseract();
    // 합성 원본에 있는 문장이다.
    for (name, expected) in [
        ("d3_image_only", "장애 대응 절차를 문서화하고"),
        ("d4_mixed_text_and_image", "타입스크립트로 배치 작업과"),
        ("d5_numbers_in_table", "처리량 1200 1850"),
    ] {
        let started = Instant::now();
        let outcome = parser.parse(fixture(name), config()).await.expect(name);
        let read: Vec<_> = outcome
            .document()
            .pages
            .iter()
            .filter(|page| page.warnings.contains(&ParseWarning::OcrText))
            .collect();
        assert!(!read.is_empty(), "{name}: OCR로 읽은 쪽이 없다");
        assert!(
            read.iter().any(|page| page.text.contains(expected)),
            "{name}"
        );
        // 합성 문서라 인식 결과를 출력해도 개인정보가 없다.
        for page in read {
            println!(
                "{name} p{} {:?}:\n{}",
                page.page_index,
                started.elapsed(),
                page.text
            );
        }
        assert!(matches!(outcome, ParseOutcome::Parsed(_)), "{name}");
    }
}

#[tokio::test]
#[ignore = "Tesseract가 필요하다. 모듈 문서 참고"]
async fn recognized_contacts_are_masked() {
    let outcome = tesseract()
        .parse(fixture("d11_scanned_contact"), config())
        .await
        .expect("스캔 이력서");
    let text = outcome
        .document()
        .pages
        .iter()
        .map(|page| page.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    // 원본이 인식됐어야 마스킹 확인이 의미가 있다.
    assert!(text.contains("narae.test@example.com"), "{text}");
    assert!(text.contains("010-0000-1234"), "{text}");
    let masked = mask(&minimal_text(&text).text, &Identifiers::default());
    println!("{}", masked.text);
    assert!(!masked.text.contains("narae.test"));
    assert!(!masked.text.contains("0000-1234"));
}
