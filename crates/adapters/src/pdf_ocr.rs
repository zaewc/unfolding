//! 이미지 PDF 쪽의 로컬 OCR(#470). `LopdfParser`가 텍스트를 찾지 못한 쪽의 내장 이미지를
//! Tesseract 별도 process에 stdin으로 넘긴다. 임시 파일과 외부 전송이 없다.
//!
//! OCR은 최선 노력이다. 미설치·실패·상한 초과에서는 그 쪽이 누락으로 남고 `LopdfParser`의
//! 결과가 그대로 나간다. 이미지와 인식 결과는 개인정보라 로그·오류에 남기지 않는다.
//!
//! 한계: 쪽 전체를 렌더하지 않으므로 JPEG와 8-bit 회색조·RGB 이미지만 읽는다.
//! 텍스트가 충분한 쪽 안의 이미지는 읽지 않는다.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lopdf::{Document, LoadOptions, ObjectId, xobject::PdfImage};
use unfolding_domain::document_parse::{
    DocumentParser, PageCoverage, ParseConfig, ParseFailure, ParseOutcome, ParseWarning,
    ParsedDocument, ParsedPage,
};

use crate::pdf_parser::{LopdfParser, PARSER_VERSION, normalize, spans_of};

// shortcut: 고정 상한이다. 실제 문서 표본이 승인되면(#178) 설정으로 옮긴다.
const MAX_PIXELS: i64 = 40_000_000;
const MAX_TEXT_BYTES: u64 = 1_000_000;

/// 기본값은 OCR을 끈다. 이때 결과는 `LopdfParser`와 같다.
#[derive(Debug, Clone, Default)]
pub struct OcrParser {
    /// `tesseract` 실행 파일. `None`이면 OCR을 하지 않는다.
    pub command: Option<PathBuf>,
    /// `None`이면 설치 기본 경로를 쓴다. `kor`와 `eng` 데이터가 필요하다.
    pub tessdata: Option<PathBuf>,
}

impl OcrParser {
    /// `UNFOLDING_OCR_TESSERACT`(실행 파일)가 있으면 OCR을 켠다.
    /// `UNFOLDING_OCR_TESSDATA`는 언어 데이터 폴더다.
    pub fn from_env() -> Self {
        let path = |name| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        Self {
            command: path("UNFOLDING_OCR_TESSERACT"),
            tessdata: path("UNFOLDING_OCR_TESSDATA"),
        }
    }
}

impl DocumentParser for OcrParser {
    async fn parse(
        &self,
        bytes: Vec<u8>,
        config: ParseConfig,
    ) -> Result<ParseOutcome, ParseFailure> {
        self.parse_holding(bytes, config, ()).await
    }
}

impl OcrParser {
    /// Like `parse`, but `hold` is dropped only when every blocking job has ended,
    /// including a text parse that outlived its timeout. Use it for a concurrency permit.
    pub async fn parse_holding<H: Send + Sync + 'static>(
        &self,
        bytes: Vec<u8>,
        config: ParseConfig,
        hold: H,
    ) -> Result<ParseOutcome, ParseFailure> {
        let hold = Arc::new(hold);
        let deadline = Instant::now() + config.limits.timeout;
        let base = LopdfParser
            .parse_holding(bytes.clone(), config, hold.clone())
            .await;
        if self.command.is_none()
            || !matches!(
                base,
                Ok(ParseOutcome::Partial { .. }) | Err(ParseFailure::UnsupportedScanned)
            )
        {
            return base;
        }
        let ocr = self.clone();
        let fallback = base.clone();
        tokio::task::spawn_blocking(move || {
            let _hold = hold;
            ocr.fill(&bytes, config, deadline, base)
        })
        .await
        .unwrap_or(fallback)
    }
}

impl OcrParser {
    /// `base`의 누락 쪽을 읽어 채운다. 하나도 읽지 못하면 `base`를 그대로 돌려준다.
    fn fill(
        &self,
        bytes: &[u8],
        config: ParseConfig,
        deadline: Instant,
        base: Result<ParseOutcome, ParseFailure>,
    ) -> Result<ParseOutcome, ParseFailure> {
        let mut budget =
            usize::try_from(config.limits.max_decompressed_bytes).unwrap_or(usize::MAX);
        let options = LoadOptions {
            max_decompressed_size: Some(budget),
            ..LoadOptions::default()
        };
        let Ok(doc) = Document::load_mem_with_options(bytes, options) else {
            return base;
        };
        let ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
        let (mut document, missing) = match base.clone() {
            Ok(ParseOutcome::Partial {
                document,
                missing_pages,
            }) => (document, missing_pages),
            _ => (
                ParsedDocument {
                    parser_version: PARSER_VERSION.to_string(),
                    page_count: ids.len() as u32,
                    pages: Vec::new(),
                    warnings: Vec::new(),
                },
                (0..ids.len() as u32).collect(),
            ),
        };

        let mut still_missing = Vec::new();
        let mut added = false;
        for page_index in missing {
            let text = ids
                .get(page_index as usize)
                .map(|&id| self.read_page(&doc, id, &mut budget, deadline))
                .unwrap_or_default();
            let text = normalize(&text);
            let text_chars = text.chars().filter(|c| !c.is_whitespace()).count();
            if text_chars < config.min_page_chars {
                still_missing.push(page_index);
                continue;
            }
            added = true;
            document.pages.push(ParsedPage {
                page_index,
                spans: spans_of(page_index, &text),
                text,
                coverage: PageCoverage {
                    text_chars,
                    has_text: true,
                },
                warnings: vec![ParseWarning::OcrText],
            });
        }
        if !added {
            return base;
        }
        document.pages.sort_by_key(|page| page.page_index);
        document.parser_version = format!("{PARSER_VERSION}+tesseract");
        Ok(if still_missing.is_empty() {
            ParseOutcome::Parsed(document)
        } else {
            ParseOutcome::Partial {
                document,
                missing_pages: still_missing,
            }
        })
    }

    fn read_page(
        &self,
        doc: &Document,
        id: ObjectId,
        budget: &mut usize,
        deadline: Instant,
    ) -> String {
        let mut text = String::new();
        for image in doc.get_page_images(id).unwrap_or_default() {
            if Instant::now() >= deadline {
                break;
            }
            let Some(input) = encode(doc, &image, budget) else {
                continue;
            };
            if let Some(found) = self.recognize(&input, deadline) {
                text.push_str(&found);
                text.push('\n');
            }
        }
        text
    }

    /// 기한이 지나면 process를 죽인다.
    fn recognize(&self, image: &[u8], deadline: Instant) -> Option<String> {
        let mut command = Command::new(self.command.as_ref()?);
        // psm 4(한 단, 크기 다양): 기본값은 긴 줄을 둘로 갈라 순서를 섞었다.
        command.args(["stdin", "stdout", "-l", "kor+eng", "--psm", "4"]);
        if let Some(dir) = &self.tessdata {
            command.arg("--tessdata-dir").arg(dir);
        }
        let mut child = command
            .env("OMP_THREAD_LIMIT", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        std::thread::scope(|scope| {
            scope.spawn(move || {
                // 먼저 종료한 process에 쓰면 실패한다. 종료 상태로 판단한다.
                let _ = stdin.write_all(image);
            });
            let reader = scope.spawn(move || {
                let mut out = Vec::new();
                stdout
                    .take(MAX_TEXT_BYTES)
                    .read_to_end(&mut out)
                    .ok()
                    .map(|_| out)
            });
            let status = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break Some(status),
                    Ok(None) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break None;
                    }
                }
            };
            let out = reader.join().ok().flatten()?;
            status?
                .success()
                .then(|| String::from_utf8_lossy(&out).into_owned())
        })
    }
}

/// Tesseract가 읽는 형식으로 바꾼다. JPEG는 그대로, 나머지는 PGM·PPM으로 감싼다.
fn encode(doc: &Document, image: &PdfImage<'_>, budget: &mut usize) -> Option<Vec<u8>> {
    let (width, height) = (image.width, image.height);
    if width <= 0 || height <= 0 || width.checked_mul(height)? > MAX_PIXELS {
        return None;
    }
    let filters = image.filters.clone().unwrap_or_default();
    if filters == ["DCTDecode"] {
        return Some(image.content.to_vec());
    }
    // 팔레트 번호는 밝기가 아니다.
    if image.bits_per_component != Some(8) || image.color_space.as_deref() == Some("Indexed") {
        return None;
    }
    let pixels = match filters.as_slice() {
        [] => image.content.to_vec(),
        [only] if only == "FlateDecode" => doc
            .get_object(image.id)
            .ok()?
            .as_stream()
            .ok()?
            .decompressed_content_with_limit(*budget)
            .ok()?,
        _ => return None,
    };
    *budget = budget.saturating_sub(pixels.len());
    netpbm(width as usize, height as usize, &pixels)
}

fn netpbm(width: usize, height: usize, pixels: &[u8]) -> Option<Vec<u8>> {
    let area = width.checked_mul(height)?;
    let magic = match pixels.len() {
        len if len == area => "P5",
        len if Some(len) == area.checked_mul(3) => "P6",
        _ => return None,
    };
    let mut out = format!("{magic}\n{width} {height}\n255\n").into_bytes();
    out.extend_from_slice(pixels);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::netpbm;

    #[test]
    fn netpbm_matches_channels_to_length() {
        assert!(netpbm(2, 1, &[0, 255]).is_some_and(|out| out.starts_with(b"P5\n2 1\n")));
        assert!(netpbm(1, 1, &[1, 2, 3]).is_some_and(|out| out.starts_with(b"P6\n")));
        assert!(netpbm(2, 2, &[0, 1]).is_none());
    }
}
