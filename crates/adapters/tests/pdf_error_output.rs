//! #303: no document content in anything the parser port returns. A sentinel is
//! planted in object strings, names, stream content, metadata and malformed
//! structure; the `Display` and `Debug` of every result must stay free of it.

use std::io::Write;
use std::time::Duration;

use unfolding_adapters::pdf_parser::LopdfParser;
use unfolding_domain::document_parse::{
    DocumentParser, ParseConfig, ParseFailure, ParseLimits, ParseOutcome,
};

const S: &str = "SENTINEL-9f3a7c";

fn config() -> ParseConfig {
    ParseConfig {
        limits: ParseLimits {
            max_pages: 50,
            max_decompressed_bytes: 8 << 20,
            timeout: Duration::from_secs(10),
            max_objects: 10_000,
        },
        min_page_chars: 10,
    }
}

/// Builds a PDF from object bodies (object n = bodies[n-1]) with a correct xref.
fn build(bodies: &[String], trailer_extra: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in bodies.iter().enumerate() {
        offsets.push(out.len());
        write!(out, "{} 0 obj\n{body}\nendobj\n", i + 1).unwrap();
    }
    let xref = out.len();
    write!(out, "xref\n0 {}\n0000000000 65535 f \n", bodies.len() + 1).unwrap();
    for o in offsets {
        writeln!(out, "{o:010} 00000 n ").unwrap();
    }
    write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R {trailer_extra} >>\nstartxref\n{xref}\n%%EOF\n",
        bodies.len() + 1
    )
    .unwrap();
    out
}

fn stream(dict: &str, content: &str) -> String {
    format!(
        "<< /Length {} {dict} >>\nstream\n{content}\nendstream",
        content.len()
    )
}

/// Catalog, pages, page, content (object 4), font (object 5) with overrides.
fn doc(
    page_extra: &str,
    content: &str,
    content_dict: &str,
    font: &str,
    extra: &[String],
) -> Vec<u8> {
    let mut bodies = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R >> >> {page_extra} >>"
        ),
        stream(content_dict, content),
        font.to_owned(),
    ];
    bodies.extend_from_slice(extra);
    build(&bodies, "")
}

const FONT: &str = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>";

fn text(line: &str) -> String {
    format!("BT /F1 11 Tf 40 780 Td ({line}) Tj ET")
}

fn cases() -> Vec<(&'static str, Vec<u8>)> {
    let plain = text("Plain readable line of text here");
    let mut v: Vec<(&'static str, Vec<u8>)> = Vec::new();
    v.push((
        "sentinel in visible text",
        doc("", &text(&format!("{S} visible text line")), "", FONT, &[]),
    ));
    v.push((
        "sentinel in info metadata",
        build(
            &[
                "<< /Type /Catalog /Pages 2 0 R >>".into(),
                "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
                "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".into(),
                stream("", &plain),
                FONT.into(),
                format!("<< /Title ({S}) /Author <{}> /{S} ({S}) >>", hex(S)),
            ],
            "/Info 6 0 R",
        ),
    ));
    v.push((
        "sentinel as unknown filter name",
        doc("", &plain, &format!("/Filter /{S}"), FONT, &[]),
    ));
    v.push((
        "sentinel as filter chain with bad params",
        doc(
            "",
            &plain,
            &format!("/Filter [/FlateDecode /{S}] /DecodeParms [<< /Predictor ({S}) >> null]"),
            FONT,
            &[],
        ),
    ));
    v.push((
        "flate stream whose bytes are the sentinel",
        doc("", &format!("{S}{S}{S}"), "/Filter /FlateDecode", FONT, &[]),
    ));
    v.push((
        "ascii85 and asciihex garbage",
        doc(
            "",
            &format!("{S}~>"),
            "/Filter [/ASCII85Decode /ASCIIHexDecode]",
            FONT,
            &[],
        ),
    ));
    v.push((
        "content stream syntax error with sentinel",
        doc(
            "",
            &format!("BT /F1 11 Tf ({S} Tj << /{S} [ ({S}) ET"),
            "",
            FONT,
            &[],
        ),
    ));
    v.push((
        "content stream operator named sentinel",
        doc(
            "",
            &format!("BT /F1 11 Tf {S} ({S}) Tj ET {S}"),
            "",
            FONT,
            &[],
        ),
    ));
    v.push((
        "font differences glyph named sentinel",
        doc(
            "",
            &plain,
            "",
            &format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{S} \
                 /Encoding << /Type /Encoding /Differences [ 9999999 /{S} -4 /{S} 32 /{S} ] >> >>"
            ),
            &[],
        ),
    ));
    v.push((
        "tounicode cmap with sentinel",
        doc(
            "",
            &plain,
            "",
            "<< /Type /Font /Subtype /Type0 /BaseFont /Helvetica /ToUnicode 6 0 R >>",
            &[stream(
                "",
                &format!(
                    "/CIDInit {S} begincmap 1 beginbfchar <{}> <{}> endbfchar {S} endcmap",
                    hex(S),
                    hex(S)
                ),
            )],
        ),
    ));
    v.push((
        "dictionary key and type confusion with sentinel",
        doc(
            &format!("/{S} ({S}) /MediaBox ({S}) /Resources /{S} /Rotate ({S})"),
            &plain,
            "",
            FONT,
            &[],
        ),
    ));
    v.push((
        "contents pointing at a sentinel name and missing object",
        build(
            &[
                "<< /Type /Catalog /Pages 2 0 R >>".into(),
                "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
                format!("<< /Type /Page /Parent 2 0 R /Contents [/{S} ({S}) 99 0 R] >>"),
            ],
            "",
        ),
    ));
    v.push((
        "pages tree key named sentinel",
        build(
            &[
                format!("<< /Type /Catalog /Pages 2 0 R /{S} ({S}) >>"),
                format!("<< /Type /Pages /Kids [/{S} ({S})] /Count ({S}) >>"),
            ],
            "",
        ),
    ));
    v.push((
        "encrypt dictionary with sentinel handler",
        build(
            &[
                "<< /Type /Catalog /Pages 2 0 R >>".into(),
                "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
                "<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".into(),
                stream("", &plain),
                format!("<< /Filter /{S} /V 99 /R 99 /O ({S}) /U ({S}) /P -1 >>"),
            ],
            "/Encrypt 5 0 R /ID [(a) (b)]",
        ),
    ));
    v.push((
        "object stream with sentinel",
        doc(
            "",
            &plain,
            "",
            FONT,
            &[stream(
                "/Type /ObjStm /N 1 /First 4",
                &format!("99 0 << /{S} ({S}) >> {S}"),
            )],
        ),
    ));
    // Malformed raw files.
    v.push((
        "no objects at all",
        format!("%PDF-1.4\n{S} {S}\n%%EOF").into_bytes(),
    ));
    v.push((
        "garbage xref table",
        format!(
            "%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\nxref\n0 1\n{S} {S}\ntrailer\n<< /Size 1 /Root ({S}) >>\nstartxref\n{S}\n%%EOF"
        )
        .into_bytes(),
    ));
    v.push((
        "startxref pointing into sentinel text",
        format!(
            "%PDF-1.4\n{S}{S}{S}\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\ntrailer\n<< /Root 1 0 R >>\nstartxref\n12\n%%EOF"
        )
        .into_bytes(),
    ));
    v.push((
        "unterminated object with sentinel",
        format!("%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages ({S} ").into_bytes(),
    ));
    v.push((
        "bad object header and numbers",
        format!("%PDF-1.4\n{S} 0 obj\n<< /K ({S}) >>\nendobj\n99999999999999999999 0 obj\n<<>>\nendobj\ntrailer\n<< /Root {S} >>").into_bytes(),
    ));
    v.push(("truncated stream with sentinel", {
        let mut b = doc("", &plain, "", FONT, &[]);
        b.truncate(b.len() / 2);
        b.extend_from_slice(S.as_bytes());
        b
    }));
    v.push((
        "stream length lies and data holds sentinel",
        build(
            &[
                "<< /Type /Catalog /Pages 2 0 R >>".into(),
                "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
                "<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".into(),
                format!("<< /Length 999999 >>\nstream\n{S}\nendstream"),
            ],
            "",
        ),
    ));
    v
}

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

fn shown(result: &Result<ParseOutcome, ParseFailure>) -> (String, String) {
    match result {
        Ok(outcome) => (format!("{outcome:?}"), format!("{outcome:?}")),
        Err(e) => (e.to_string(), format!("{e:?}")),
    }
}

#[tokio::test]
async fn parser_results_never_contain_document_content() {
    let mut errors = 0;
    for (name, bytes) in cases() {
        let result = tokio::time::timeout(
            Duration::from_secs(20),
            LopdfParser.parse(bytes.clone(), config()),
        )
        .await
        .unwrap_or_else(|_| panic!("{name}: parse hung"));
        let (display, debug) = shown(&result);
        assert!(!display.contains(S), "{name}: Display leaked: {display}");
        assert!(!debug.contains(S), "{name}: Debug leaked: {debug}");
        assert!(
            !debug.contains(&hex(S)) && !display.contains("SENTINEL"),
            "{name}: leaked in another form"
        );
        if let Err(e) = &result {
            errors += 1;
            // Errors are stable codes, nothing else.
            assert!(
                matches!(
                    e.to_string().as_str(),
                    "rejected_corrupt"
                        | "rejected_encrypted"
                        | "rejected_limit"
                        | "unsupported_scanned"
                        | "parse_failed"
                ),
                "{name}: unexpected error text {e}"
            );
        }
    }
    assert!(
        errors >= 8,
        "the corpus must make the parser fail, got {errors}"
    );
}

/// Why the adapter must map instead of forward: lopdf error values can carry
/// strings and bytes taken from the document (`Syntax`, `DictKey`, `InvalidStream`
/// and others; `UnsupportedSecurityHandler` holds raw bytes in `Debug`), so forwarding any of them would leak.
#[test]
fn canary_lopdf_errors_can_carry_input() {
    use lopdf::Error;
    let carriers = [
        Error::Syntax(S.into()),
        Error::DictKey(S.into()),
        Error::InvalidStream(S.into()),
        Error::InvalidObjectStream(S.into()),
        Error::InvalidOutline(S.into()),
        Error::InvalidInlineImage(S.into()),
        Error::NumericCast(S.into()),
        Error::InvalidEncodingDifferenceGlyph { name: S.into() },
    ];
    for e in carriers {
        assert!(
            format!("{e} {e:?}").contains(S),
            "{e:?} does not carry input"
        );
    }
}
