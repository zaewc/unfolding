# 합성 PDF corpus

(테스트 fixture 설명이며 별도 문서가 아니므로 docs/README.md 색인에 넣지 않는다.)

> **[확인]** PDF parser adapter(#276) 테스트용 합성 문서 11개. 실제 이력서·개인정보·외부 다운로드 파일은 없고 본문은 모두 지어낸 문장이다.
> 전체 크기 약 300KB(가장 큰 파일 123KB). 계획은 [document-ingestion.md](../../../docs/architecture/document-ingestion.md)의 "합성 corpus 계획"(D1–D10)이다.

## 파일과 기대 결과

기대 결과는 `crates/adapters/tests/pdf_parser.rs`가 검증한다(테스트용 예시 상한: 500쪽, 해제 8MiB, 객체 10,000, 쪽당 비공백 10자).

| 파일 | 계획 | 내용 | 기대 결과 |
| --- | --- | --- | --- |
| `d1_korean_single_column.pdf` | D1 | 한국어 단일 단, 5줄 | `parsed`, 줄 단위 5 span |
| `d2_two_column.pdf` | D2 | 두 단, 스트림 순서가 단별 | `parsed` + `reading_order_suspected` |
| `d3_image_only.pdf` | D3 | 글자를 그린 PNG 한 장 | `unsupported_scanned` |
| `d4_mixed_text_and_image.pdf` | D4 | 텍스트/이미지/텍스트 3쪽 | `partial`, 누락 쪽 `[1]` |
| `d5_numbers_in_table.pdf` | D5 | 1쪽 텍스트 표, 2쪽 이미지 표 | `partial`, 누락 쪽 `[1]`, 1쪽 숫자 추출 |
| `d6_encrypted.pdf` | D6 | AES-256(R6), 사용자 암호 있음 | `rejected_encrypted` |
| `d7_flate_bomb.pdf` | D7 | 내용 스트림 1개가 64MiB로 풀림(디스크 66KB) | `rejected_limit` (해제량) |
| `d7_huge_page_count.pdf` | D7 | `/Count 2000000000`, 실제 1쪽 | `rejected_limit` (쪽 수) |
| `d7_many_pages.pdf` | D7 | 실제 800쪽 | `rejected_limit` (쪽 수) |
| `d7_truncated.pdf` | D7 | D1의 앞 절반 | `rejected_corrupt` |
| `d9_prompt_injection_text.pdf` | D9 | 본문에 지시문 형태 문장 | `parsed`, 지시문은 일반 텍스트 span |

`d11_scanned_contact.pdf`(#470): 지어낸 이메일·전화가 든 JPEG 한 쪽. OCR 뒤 마스킹을 `crates/adapters/tests/pdf_ocr.rs`가 확인한다. Pillow 11.3.0과 SUIT-Regular로 그려 `PDF`로 저장했다.

D8(확장자·MIME 위조)은 intake(#257) 테스트, D10은 job 단계 범위라 여기에 없다.

## 생성 방법

저장소 밖의 일회용 Python 스크립트(커밋하지 않음)와 임시 venv로 만들었다. 스크립트는 따로 두지 않았으므로 재생성은 아래 절차를 따른다.

- 도구(**[확인]** 2026-12-01 임시 venv에서 `pip list`로 확인한 설치 버전): `fpdf2` 2.8.4, `fonttools` 4.60.2, `Pillow` 11.3.0, `pikepdf` 9.11.0.
- 글꼴: 저장소의 `fonts/SUIT-Regular.otf`(SIL OFL 1.1; **[확인]** 2026-12-01 저장소 `fonts/OFL.txt` 헤더)에서 필요한 글리프만 subset하고 CFF 윤곽을 TrueType으로 바꿔 fpdf2로 임베드했다. 임베드 글꼴이 ToUnicode를 가지므로 한국어 추출이 가능하다. 시스템 글꼴(Apple SD Gothic Neo)은 라이선스 때문에 쓰지 않았다.
- D1/D2/D9: fpdf2 텍스트 셀(A5, 12pt). D2는 왼쪽 단 전체를 쓴 뒤 오른쪽 단을 쓴다.
- D3/D4/D5: Pillow로 같은 글꼴의 글자를 그린 회색조 PNG를 페이지에 넣었다(텍스트 레이어 없음).
- D6: D1을 `pikepdf`로 R=6 암호화(사용자/소유자 암호는 합성 문자열).
- D7: 직접 쓴 PDF 바이트. 폭탄은 0 바이트 64MiB를 deflate(약 1000:1)로 압축한 내용 스트림 하나.
- D7 truncated: D1 바이트의 앞 절반.

## 한국어 이력서 corpus (#302)

**[확인]** `resume_ko_single_column.pdf`, `resume_ko_two_column.pdf`, `resume_ko_table.pdf`, `resume_ko_split_runs.pdf`(각 12–16KB). 이름·이메일(example.com)·전화(010-0000-xxxx, 02-555-xxxx)·주민번호 모양 숫자(유효한 날짜)·`계좌` 뒤 계좌 모양 숫자·카드 테스트 번호·URL·호칭(님, 팀장, 책임) 이름은 모두 지어낸 값이다. 제목은 인적사항·경력·프로젝트·기술·학력. `split_runs`는 값을 별도 text run(`Tj`)과 줄로 쪼갠다(전화 `010`/`-0000-`/`5001`, 이메일 `@` 앞뒤, URL·주민번호·계좌의 줄 바꿈). 두 단은 왼쪽 단 전체 뒤에 오른쪽 단, 표는 칸마다 별도 셀이다. 기대 결과는 `crates/adapters/tests/korean_resume_e2e.rs`가 검증한다.

생성(저장소 밖 일회용 스크립트, 커밋 안 함, **[확인]** 2026-12-02 임시 venv의 `fpdf2` 2.8.4, `fonttools` 4.60.2): 위 "생성 방법"과 같은 SUIT-Regular subset(CFF→TrueType) 임베드, A5 12pt 안팎, 셀·`text()` 위치 지정으로 배치했다.

**한계 [확인]:** 모두 작고 깨끗한 합성 파일이다. Word/한글/LaTeX/Google Docs 출력, 스캔 후 OCR 텍스트 레이어, 비표준 인코딩·CID 폰트 변형, 실제 이력서 레이아웃은 포함하지 않는다.
