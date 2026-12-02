//! Synthetic-data tests for the masker and minimal-text builder (#270).

use unfolding_domain::profile::masking::{Identifiers, Kind, Masked, mask};
use unfolding_domain::profile::minimal::{Confidence, minimal_text};
use unfolding_domain::profile::residual::WarningKind;

fn m(text: &str) -> Masked {
    mask(text, &Identifiers::default())
}

fn kinds(text: &str) -> Vec<Kind> {
    m(text).replacements.iter().map(|r| r.kind).collect()
}

fn assert_masks(kind: Kind, samples: &[&str]) {
    for s in samples {
        let out = m(&format!("연락: {s} 끝"));
        assert_eq!(out.replacements.len(), 1, "sample {s:?} -> {out}");
        assert_eq!(out.replacements[0].kind, kind, "sample {s:?}");
        assert!(out.text.ends_with("] 끝"), "{s:?} -> {}", out.text);
    }
}

fn assert_unmasked(samples: &[&str]) {
    for s in samples {
        let out = m(s);
        assert!(
            out.replacements.is_empty(),
            "false positive on {s:?}: {out}"
        );
        assert_eq!(out.text, *s);
    }
}

#[test]
fn emails_with_variants() {
    assert_masks(
        Kind::Email,
        &[
            "a.b+tag@example.com",
            "USER_1@Sub.Example.co.kr",
            "ｕｓｅｒ＠ｅｘａｍｐｌｅ．ｃｏｍ",
        ],
    );
    assert_unmasked(&["not an @ sign", "a@b", "@handle mention"]);
}

#[test]
fn phone_formats() {
    assert_masks(
        Kind::Phone,
        &[
            "010-1234-5678",
            "010 1234 5678",
            "010.1234.5678",
            "01012345678",
            "011-123-4567",
            "02-123-4567",
            "02-1234-5678",
            "031-123-4567",
            "(02) 1234-5678",
            "070-1234-5678",
            "+82 10-1234-5678",
            "+82-10-1234-5678",
            "+82 (0)10-1234-5678",
            "+821012345678",
            "+82 2-123-4567",
            "０１０－１２３４－５６７８",
        ],
    );
}

#[test]
fn line_split_numbers() {
    assert_masks(Kind::Phone, &["010-1234-\n5678", "010\n1234\n5678"]);
    assert_masks(Kind::CardOrAccount, &["4111 1111\n1111 1111"]);
}

#[test]
fn resident_id_variants_and_guards() {
    assert_masks(
        Kind::ResidentId,
        &[
            "900101-1234567",
            "9001011234567",
            "900101 2345678",
            "０１０２０３－３１２３４５６",
        ],
    );
    assert_unmasked(&[
        "123456-1234567",
        "991332-1234567",
        "900101-9234567",
        "20240101 1234567",
    ]);
}

#[test]
fn urls_are_masked_including_repositories() {
    assert_masks(
        Kind::Url,
        &[
            "https://github.com/user/repo",
            "http://example.com/a?b=c#d",
            "www.example.com",
            "github.com/user",
            "linkedin.com/in/someone",
            "HTTPS://Example.COM/Path",
        ],
    );
    let out = m("see (https://example.com/x). Next");
    assert_eq!(out.text, "see ([URL_1]). Next");
    assert_unmasked(&["github.com", "the www prefix", "e.g. file.rs"]);
}

#[test]
fn card_and_account() {
    assert_masks(
        Kind::CardOrAccount,
        &[
            "4111 1111 1111 1111",
            "4111-1111-1111-1111",
            "4111111111111111",
            "378282246310005",
            "계좌번호: 110-123-456789",
            "account 3333-12-345678",
            "입금 1002-123-456789",
        ],
    );
    assert_unmasked(&[
        "4111 1111 1111 1112",
        "1234567890",
        "110-123-456789",
        "1700000000000",
        "2023.01-2024.03",
    ]);
}

#[test]
fn false_positive_guards() {
    assert_unmasked(&[
        "2024",
        "2023.01-2024.03",
        "2023.01 - 2024.03 재직",
        "version 1.2.3 and v10.20.30",
        "fixes #123 and #4521",
        "commit 3f786850e387550fdab836ed7e6dc881de23001b",
        "localhost:8080 and :9090",
        "1,234,567 requests",
        "20240101",
    ]);
}

#[test]
fn same_value_same_placeholder() {
    let out = m("a@x.com b@x.com A@X.com 010-1111-2222 01011112222");
    assert_eq!(
        out.text,
        "[EMAIL_1] [EMAIL_2] [EMAIL_1] [PHONE_1] [PHONE_1]"
    );
    assert_eq!(out.counts_by_kind[&Kind::Email], 3);
    assert_eq!(out.counts_by_kind[&Kind::Phone], 2);
}

#[test]
fn idempotent_and_numbering_continues() {
    let once = m("a@x.com 010-1111-2222 https://x.com/y 4111111111111111");
    let twice = mask(&once.text, &Identifiers::default());
    assert_eq!(twice.text, once.text);
    assert!(twice.replacements.is_empty());
    let more = m(&format!("{} c@x.com", once.text));
    assert!(more.text.ends_with("[EMAIL_2]"), "{}", more.text);
}

#[test]
fn user_identifiers() {
    let ids = Identifiers::new([
        "김하늘",
        "  Alex Synthetic ",
        "서울시 가상구 예시로 123",
        "",
        "a",
        "홍",
    ]);
    assert_eq!(ids.len(), 3);
    let out = mask(
        "김하늘은 alex synthetic 입니다. ALEX SYNTHETIC / 서울시 가상구 예시로 123 / 김하",
        &ids,
    );
    assert_eq!(
        out.text,
        "[USER_1]은 [USER_2] 입니다. [USER_2] / [USER_3] / 김하"
    );
    assert_eq!(out.counts_by_kind[&Kind::UserIdentifier], 4);
    let latin = mask("Bobby and Bobbyline", &Identifiers::new(["bobby"]));
    assert_eq!(latin.text, "[USER_1] and Bobbyline");
    assert!(Identifiers::new(["ab", "x"]).is_empty());
}

#[test]
fn mapping_round_trip() {
    let src = "이름 김하늘, a@x.com 로 연락 010-1111-2222 또는 https://x.com/y 끝. 다시 a@x.com";
    let out = mask(src, &Identifiers::new(["김하늘"]));
    let orig: Vec<char> = src.chars().collect();
    let masked: Vec<char> = out.text.chars().collect();
    for r in &out.replacements {
        let o: String = orig[r.original_range.clone()].iter().collect();
        let mk: String = masked[r.masked_range.clone()].iter().collect();
        assert_eq!(mk, r.placeholder);
        assert_ne!(o, mk);
        assert_eq!(
            out.to_original_range(r.masked_range.clone()),
            Some(r.original_range.clone())
        );
    }
    // Plain text outside placeholders maps to identical text.
    let tail_start = out
        .text
        .find("끝")
        .map(|b| out.text[..b].chars().count())
        .unwrap_or(0);
    let mapped = out
        .to_original_range(tail_start..tail_start + 2)
        .unwrap_or(0..0);
    let want: String = orig[mapped].iter().collect();
    assert_eq!(want, "끝.");
    // A range spanning a placeholder widens to the original value.
    let first = &out.replacements[1];
    let span = first.masked_range.start - 1..first.masked_range.end + 1;
    let back = out.to_original_range(span).unwrap_or(0..0);
    let got: String = orig[back].iter().collect();
    assert!(got.contains("a@x.com"));
    assert_eq!(
        out.to_original_range(0..out.text.chars().count()),
        Some(0..orig.len())
    );
    assert_eq!(
        out.to_original_range(std::ops::Range { start: 5, end: 2 }),
        None
    );
    assert_eq!(out.to_original_range(0..10_000), None);
}

#[test]
fn residual_warnings_for_names() {
    let out = m(
        "협업: 박서준님, 이영희 매니저, 홍길동 대표, 대표 최민우. Reviewed by Dr. Jane Doe; John Smith, CEO; Manager: Ann Lee.",
    );
    let ko = out
        .warnings
        .iter()
        .filter(|w| w.kind == WarningKind::HangulNameNearTitle)
        .count();
    let en = out
        .warnings
        .iter()
        .filter(|w| w.kind == WarningKind::LatinNameNearTitle)
        .count();
    assert!(ko >= 4, "{ko}");
    assert!(en >= 3, "{en}");
    assert!(
        out.text.contains("박서준") && out.text.contains("Jane Doe"),
        "names are warned, not replaced"
    );
    assert!(
        m("Rust 백엔드 개발자, Senior Software Engineer")
            .warnings
            .is_empty()
    );
}

#[test]
fn masked_identifier_is_not_warned_twice() {
    let out = mask("김하늘님 연락", &Identifiers::new(["김하늘"]));
    assert!(out.warnings.is_empty());
}

#[test]
fn debug_and_display_hide_values() {
    let secret = "김하늘 haneul@example.com 010-0000-1234 900101-1234567";
    let ids = Identifiers::new(["김하늘"]);
    let out = mask(secret, &ids);
    let shown = format!(
        "{out:?} {out} {ids:?} {ids} {:?} {}",
        out.replacements, out.replacements[0]
    );
    for needle in [
        "김하늘",
        "haneul",
        "example.com",
        "0000-1234",
        "900101",
        "[EMAIL_1]",
        "[PHONE_1]",
    ] {
        assert!(!shown.contains(needle), "{needle} leaked: {shown}");
    }
    assert!(shown.contains("count: 1") && shown.contains("EMAIL"));
    let min = minimal_text("경력\n김하늘 비밀");
    assert!(!format!("{min:?} {:?}", min.sections).contains("비밀"));
}

#[test]
fn corpus_has_zero_known_misses() {
    let ids = Identifiers::new([
        "김하늘",
        "서울시 가상구 예시로 123",
        "Alex Synthetic",
        "99 Example Street, Faketown",
    ]);
    let ko = include_str!("../../../tests/fixtures/pii/resume_ko.txt");
    let en = include_str!("../../../tests/fixtures/pii/resume_en.txt");
    let must_vanish = [
        "김하늘",
        "010-0000-1234",
        "02-555-0123",
        "01099998888",
        "haneul.kim@example.com",
        "서울시 가상구 예시로 123",
        "900101-1234567",
        "https://blog.example.com/haneul",
        "github.com/haneul-synthetic",
        "4111 1111 1111 1111",
        "123-456-789012",
        "110-123-456789",
        "Alex Synthetic",
        "+82 10-0000-4321",
        "(02) 555-0199",
        "Alex.Synthetic@Example.org",
        "https://www.linkedin.com/in/alex-synthetic",
        "99 Example Street, Faketown",
        "3333-12-345678",
        "5500 0000 0000 0004",
    ];
    let must_stay = [
        "2023.01-2024.03",
        "Rust 1.75로",
        "#123",
        "3f786850e387550fdab836ed7e6dc881de23001b",
        ":8080",
        "2024년",
        "v1.2.3",
        "Rust 1.75.0",
        "#4521",
        "9fceb02d0ae598e95dc970b74767f19372d61af8",
        ":9090",
        "2022.05-2024.02",
        "2023.",
    ];
    let (mut found, mut missed) = (0, Vec::new());
    for doc in [ko, en] {
        let out = mask(doc, &ids);
        for v in must_vanish.iter().filter(|v| doc.contains(**v)) {
            found += 1;
            if out.text.contains(v) {
                missed.push(*v);
            }
        }
        for s in must_stay.iter().filter(|s| doc.contains(**s)) {
            assert!(out.text.contains(s), "false positive removed {s:?}");
        }
        assert!(!out.warnings.is_empty());
    }
    assert!(found >= 20, "corpus lost entries: {found}");
    assert!(
        missed.is_empty(),
        "known misses: {} of {found}",
        missed.len()
    );
}

#[test]
fn minimal_text_drops_personal_block() {
    let ko = include_str!("../../../tests/fixtures/pii/resume_ko.txt");
    let min = minimal_text(ko);
    assert_eq!(min.confidence, Confidence::High);
    assert_eq!(min.sections.len(), 3);
    assert!(
        !min.text.contains("인적사항")
            && !min.text.contains("010-0000")
            && !min.text.contains("주민")
    );
    assert!(
        min.text.starts_with("경력")
            && min.text.contains("프로젝트")
            && min.text.contains("Rust, TypeScript")
    );
    let chars: Vec<char> = ko.chars().collect();
    for s in &min.sections {
        let slice: String = chars[s.original_range.clone()].iter().collect();
        assert!(slice.starts_with(&s.heading) && min.text.contains(&slice));
    }
    let en = minimal_text(include_str!("../../../tests/fixtures/pii/resume_en.txt"));
    assert_eq!(en.confidence, Confidence::High);
    assert!(!en.text.contains("Personal Details") && en.text.starts_with("Work Experience"));
}

#[test]
fn minimal_text_without_headings_is_low_confidence() {
    let text = "그냥 자유 형식 문장입니다.\n- 업무 자동화 스크립트 작성\n010-1234-5678";
    let min = minimal_text(text);
    assert_eq!(min.confidence, Confidence::Low);
    assert_eq!(min.text, text);
    assert!(min.sections.is_empty());
    assert_eq!(minimal_text("").confidence, Confidence::Low);
    assert_eq!(
        minimal_text("Education\nSomewhere U").confidence,
        Confidence::Low
    );
    assert_eq!(
        minimal_text("Name\nSkills\nRust").confidence,
        Confidence::Medium
    );
}

#[test]
fn minimal_then_mask_composes() {
    let min = minimal_text("인적사항\n010-1234-5678\n\n프로젝트\n연락 a@x.com 으로 문의");
    let out = m(&min.text);
    assert_eq!(out.text, "프로젝트\n연락 [EMAIL_1] 으로 문의");
    assert_eq!(
        kinds("x@y.com 010-1234-5678"),
        vec![Kind::Email, Kind::Phone]
    );
}

// Regression tests from the Korean resume PDF corpus (#302): PDF text extraction
// puts each text run on its own line, so values can arrive split by a line break.

#[test]
fn email_split_across_extracted_lines_is_masked_whole() {
    for s in [
        "narae.kang\n@example\n.com",
        "narae.kang\n@example.com",
        "narae.kang@\nexample.com",
        "narae\n.kang@example.com",
    ] {
        let out = m(&format!("이메일 {s} 로 연락"));
        assert_eq!(out.replacements.len(), 1, "{s:?} -> {out}");
        assert_eq!(out.replacements[0].kind, Kind::Email);
        assert_eq!(out.text, "이메일 [EMAIL_1] 로 연락", "{s:?}");
    }
}

#[test]
fn same_email_split_differently_gets_one_placeholder() {
    let out = m("a.b\n@example.com 그리고 a.b@example.com");
    assert_eq!(out.text, "[EMAIL_1] 그리고 [EMAIL_1]");
}

#[test]
fn line_break_does_not_glue_prose_into_an_email() {
    for s in [
        "메일은 아래\nfoo@example.com",
        "end.\nfoo@example.com",
        "foo@example.com\n- 다음 항목",
        "foo@example.com\nNext line",
    ] {
        let out = m(s);
        assert_eq!(out.replacements.len(), 1, "{s:?}");
        let r = &out.replacements[0].original_range;
        let masked: String = s.chars().skip(r.start).take(r.len()).collect();
        assert_eq!(masked, "foo@example.com", "{s:?}");
    }
}

#[test]
fn url_wrapped_across_extracted_lines_is_masked_whole() {
    for s in [
        "https://blog.\nexample.com/narae\n-kang/posts",
        "https://blog.example.com/a/\nb/c",
        "https://blog.example.com/a\n-b",
    ] {
        let out = m(&format!("블로그: {s}\n경력"));
        assert_eq!(out.replacements.len(), 1, "{s:?} -> {out}");
        assert_eq!(out.replacements[0].kind, Kind::Url);
        assert_eq!(out.text, "블로그: [URL_1]\n경력", "{s:?}");
    }
}

#[test]
fn url_line_break_does_not_swallow_the_next_line() {
    for s in [
        "https://example.com/a\n- 다음 항목",
        "https://example.com/a\n다음 줄",
        "https://example.com/a.\nNext line",
        "https://example.com/a\n\n기술",
    ] {
        let out = m(s);
        assert_eq!(out.replacements.len(), 1, "{s:?}");
        let r = &out.replacements[0].original_range;
        assert_eq!(r.end, "https://example.com/a".chars().count(), "{s:?}");
    }
}
