# Document Ingestion — 문서에서 검토 가능한 경험 후보까지

> **[제안]** 상태: 설계 Proposed, PDF parser adapter(#276)만 구현(job·OCR·AI 미구현). 텍스트 PDF 우선. 이미지 PDF는 서버 로컬 OCR로 지원한다(2026-12-10 소유자 결정). OCR(#470)은 설정을 켜면 parse job과 preview에서 동작한다. 배포·CI 설치는 없다.
> **[확인]** 2026-11-29 코드·공식 자료 확인 결과는 [AI 정본](ai-architecture.md), 제품 범위는 [Profile](../product/developer-knowledge-profile.md)이다.
> **[확인]** 2026-12-01 소유자가 업로드 byte 상한을 PDF당 25MB로 정했다(25MB = 25,000,000 bytes; 소유자가 MiB가 아니라 MB라고 정정, 대화 응답). **[미결정]** #178 page·해제량·시간 상한, #179 parser/OCR·품질 기준, #180 추출 품질 수치·토큰 상한(계약은 2026-12-10 승인). 업로드 intake(#257)와 PDF parser adapter(#276, 아래)는 구현됐고 job 연결·OCR·AI 호출은 없다.

## 배경과 문제 / 목표 / 비목표

**[제안]** 이력서의 텍스트 순서와 포트폴리오의 시각적 배치는 다를 수 있다. 텍스트 추출 성공을 경험의 정확한 이해로 간주하지 않는다.
목표는 원문 위치·누락 범위·사용자 정정이 있는 경험/주장 후보다. 이번 작업의 OCR·parser 설치, 원문 전송·실제 업로드, DOCX/MD 지원 확정은 비목표다.

## 기능 요구사항 / 문서 종류

| 입력 | 처리 제안 / 복구 |
| --- | --- |
| 텍스트 PDF | 로컬 격리 parser로 page별 텍스트·읽기 순서·문자 범위/선택적 bbox 추출, 원문과 대조할 preview |
| 이미지/스캔 PDF | 현재 LLM 직접 분석 금지(모델은 이미지 입력을 지원하나 문서 이미지 전송은 #99·#178 승인 전 금지). 서버 로컬 OCR로 처리한다(2026-12-10 결정). 구현 전에는 `needs_text`로 중단하고 텍스트 PDF/수동 비민감 텍스트 입력 안내 |
| 혼합 PDF | 페이지별 text/scanned/unknown 판정; 처리 가능 범위만 partial, 빠진 페이지를 숨기지 않음 |
| 레이아웃 중심 포트폴리오 | 다단·캡션·이미지/도표·읽기 순서 손실을 경고, 수치/프로젝트 경계는 사용자 확인 전 미확정 |
| 암호/손상/의심 문서 | 비밀번호 수집·무제한 복구를 하지 않고 거절/교체 안내, 실패 임시물 정리 |
| 후속 DOCX / Markdown | 공통 ParsedDocument adapter 후보; zip 해제량·외부 relationship·raw HTML·링크 등 형식별 통제부터 설계 |

**[제안]** 텍스트가 있다는 이유로 충분하다고 판정하지 않는다. 페이지별 텍스트 비율·문자 깨짐·읽기 순서를 평가하고 unknown을 허용한다.
페이지 이미지가 필요해도 외부 전송 없이 승인된 격리 preview로만 검토한다. 외부 링크·첨부·PDF script는 실행/방문하지 않는다.

## 비기능 요구사항

**[제안]** byte/page/해제량/객체 수·CPU/메모리/시간·동시 업로드 상한을 수신/파싱 전후로 집행한다. byte 상한은 2026-12-01 소유자가 PDF당 25MB(25MB = 25,000,000 bytes)로 정했고, 나머지 숫자는 #178/#179에서 정한다.
owner별 격리·전송 전 PII/secret 최소화·원문 없는 로그·취소 후 정리·버전 재현성이 필요하다. 지원 불가와 일시 실패는 다르게 안내한다.
원본·추출문·page image·후보·캐시의 생명주기는 [개인정보 정책](../security/developer-data-privacy.md)을 따른다.

## 제안 파이프라인 / 입출력과 책임

**[제안]** 각 행의 산출물은 불변 revision을 참조한다. 검토 대기는 도메인 상태이며 장시간 실행 job/lease를 붙잡지 않는다.

| 단계 / 책임 | 입력 → 출력 후보 | 결정적 로직 / AI / 확인 |
| --- | --- | --- |
| Upload / Profile API | session·consent·허용 파일 → DocumentVersion ID·hash·검사 상태 | 소유·형식/용량 검사·격리; 업로드 동의 |
| Parse / parser adapter | version·정책 → ParsedDocument·page spans·coverage | 네트워크 없는 결정적 추출, OCR 미지원 경계 |
| Extract / AI Gateway + Profile | 최소화한 spans → ExperienceDraft·ClaimDraft | 텍스트 AI 후보, schema/span·PII 검증 후 사용자 수용/수정/삭제 |
| Discover / Integrations | 검토 경험·허용 repo 목록 → MatchCandidate 목록 | URL 정규화/권한·유사도 후보; 선택적 AI는 제한된 근거 해석만 |
| Confirm / Profile API | 후보·scope·target revision → MatchRevision | 사용자 명시 확인·동의 확인·revision 충돌 검사 |
| Analyze / 기존 Analysis | 권한 project·SHA·config → snapshot·CodeReference | 기존 결정적 추출/AI/검증 계약 재사용, 미구현 경로는 대기 |
| Map / Evidence | claim+match revision·refs → EvidenceLink | 참조/권한/정량/귀속 축 검사, 상충은 별도 검토 |
| Integrate / projection | 검증된 관계·current generation → user graph view | 결정적 투영·개념 mapping 검증, AI가 권한/성취를 쓰지 않음 |
| Assess / Assessment | 사용자 선택 concept·문항 version → Attempt·판정 | 사용자 진단 동의/답안·서버 채점, AI는 검증 대상 보조 |
| Learn / Learning | 목표·평가·허용 근거 → 모듈/레슨 추천·새 version | 맥락 생성/검증·선택 학습, 과거 성취 자동 변경 없음 |

## 스키마 후보와 provenance

**[제안]** `ParsedDocument {document_version_id, parser_version, pages:[{page_index, text, spans, coverage, warnings}]}`.
`DocumentSpan {version_id, page_index, char_start, char_end, bbox?, text_hash}`는 범위·hash·마스킹 좌표를 검증한다.
`ExperienceDraft {id, source_span_ids[], title, period:{start?,end?,precision}, role?, technologies[], claims[], urls[], unknowns[]}`.
`ClaimDraft {id, kind, text, source_span_ids[], metric?:{value,unit,baseline?,method?}, interpretation, review_revision}`.
숫자/날짜를 강제 보완하지 않고 optional/unknown으로 둔다. 원문 인용과 AI 해석·사용자 정정은 별도 필드다.
추출 후보는 pending_review→accepted/corrected/rejected; 사용자 수정은 revision을 늘리고 원문 근거를 사실로 바꾸지 않는다.
게시 전 JSON·필드/enum·길이·중복 ID·span 범위·허용 참조·내용 부합을 검사한다. 파싱 성공만으로 의미 검증을 끝내지 않는다.

## AI 지원·비용 제약

**[확인]** 2026-11-29 [JEB 모델 목록](https://jeb.https.gsmsv.site/v1/models)은 `flash-next`를 text only·200K context로 명시한다.
[현재 adapter](../../crates/adapters/src/ai/mod.rs)는 문자열 content·비스트리밍 요청만 보낸다. 구조화 출력·공개 기본 단가는 [AI 정본](ai-architecture.md)에 둔다.
**[제안]** PDF 파일·이미지를 그대로 보내거나 provider JSON Schema 보장을 가정하지 않는다. 마스킹된 작은 span 묶음만 모델에 제공한다.
입력/출력·최대 1회 수리·일시 오류 재시도·총 시간/작업 예산을 각각 제한한다. 한 번의 큰 문서를 context 상한까지 채우지 않는다.
추출·매칭 해석·근거·레슨 호출 예산의 합계를 예약하고 호출별 usage를 기존 계정×서비스 원장에 정산한다. 미확정 과금은 0으로 만들지 않는다.
문서 job별 owner 인가·budget 계정·generation을 명시하고 기존 project_id=None만으로 인가/과금 귀속을 해결했다고 보지 않는다.
비용 상한 미설정·권한/동의 없음·한도 대기는 공급자 호출 전에 차단한다. 유료/인증 API 호출은 이번 조사에서 하지 않았다.

## 비동기·실패·취소

**[제안]** 단계별 job은 기존 큐·lease/fence·재시도를 재사용하되 owner/doc revision용 typed context와 원자적 산출물 등록을 먼저 설계한다.
일시 네트워크/공급자 오류만 bounded backoff; 손상/형식/범위/동의 오류는 입력 수정, 추출 미확정은 검토 대기로 전환한다.
rate/quota는 실행 시도를 소진하지 않는 대기 계약을 재사용한다. 계정 교체 자동 fallback은 금지한다.
취소·동의 철회·문서 삭제는 generation 증가→호출/파싱 중단→게시 차단→임시물/파생물 정리로 이어진다.
응답을 잃은 외부 호출은 중복 과금 가능성을 기록하고 call ID별 정산한다. 전체 파이프라인을 무조건 다시 돌리지 않는다.
진행은 실제 완료 페이지/단계·partial·검토 대기·오류 원인으로 표시하고 가짜 백분율을 만들지 않는다.

## 캐시·중복·증분

**[제안]** parse 키=owner+document hash+parser/config+정책 version; extraction 키=owner+마스킹된 span hash+schema/prompt/model+동의 generation.
동일 owner의 동일 입력 단계만 재사용하며 다른 사용자의 hash 일치로 문서 존재/내용을 노출하지 않는다.
문서 교체→해당 draft/claim/review와 종속 match/evidence 추천 stale; 수용된 사용자 정정은 새 후보와 비교하며 몰래 덮지 않는다.
repo push는 문서 파싱을 다시 하지 않고 영향 근거/레슨만, parser/model/prompt 변경은 해당 단계 이후만 무효화한다.
역참조 lineage와 삭제 tombstone으로 무효화·정리를 구분한다. 자세한 코드/매칭 무효화는 [Evidence Mapping](evidence-mapping.md)과 #185에서 검토한다.

## 대안 / trade-off / 의존성

**[제안]** 로컬 텍스트 추출은 전송·비용이 작지만 읽기 순서·도표 손실이 있다. 로컬 OCR는 수집 범위를 늘리지만 언어 품질·자원·격리/라이선스 비용이 있다.
멀티모달 직접 전송: **[확인]** 2026-11-30 `flash-next`가 이미지 입력을 지원한다고 공개 서비스 목록이 설명한다. 그러나 문서 개인정보 전송 승인(#99·#178)과 이미지 품질·비용 검증 전에는 제외한다. 수동 입력은 미지원 복구 경로다.
parser/OCR 후보는 한국어·다단·bbox·스캔·악성 문서 corpus로 정확도·유지보수·라이선스·sandbox·바이너리 크기를 비교한 뒤 #179에서 결정한다.
#177/#178 → #179 → #180 → #181/#182 매칭, 기존 #26/#39/#41/#47/#77과 연계한다.

## 위험 / 수락 기준 / 미결정

**[제안]** 레이아웃 오독·누락된 PII·가짜 수치/역할·주입·큰 파일·중복 정산이 주요 위험이다.
수락 fixture는 한국어 텍스트·다단·스캔/혼합·표/이미지 성과·날짜 없음·깨짐·암호/악성·주입·재업로드·취소·삭제/권한회수·truncation을 포함한다.
필드별 span 정확도·누락률·사용자 정정률·페이지/처리시간·토큰/실제 비용을 측정하고 cutoff는 결과 후 승인한다.
**[미결정]** #178 page/해제량/시간/전송 정책(byte 상한은 2026-12-01 결정), #179 parser/OCR/threshold, #180 필드별 품질 수락치, #185 retry/캐시 운영 상한. 구현·렌더·부하·실문서·유료 모델 검증은 NOT RUN이다.

## 입력 검증·문서 버전 계약 (#179)

**[제안]** 텍스트 PDF만 1차 지원한다. DOCX/Markdown은 같은 `DocumentParser` 포트의 후속 adapter로 두고 이번에는 구현하지 않는다.
검증 순서는 소유·동의 확인 → 확장자/MIME/magic 교차 검사 → streaming byte 상한 → 격리 저장 → 네트워크 없는 파싱이며, 앞 단계 실패 시 다음 단계로 가지 않는다.

| 상태 | 조건 | 사용자 복구 경로 |
| --- | --- | --- |
| `rejected_type` | 확장자/MIME/magic 불일치 | 지원 형식 안내 |
| `rejected_limit` | byte·페이지·해제량·객체·시간 상한 초과 | 파일 분할 또는 수동 입력 |
| `rejected_encrypted` | 암호화 PDF | 암호 해제본 업로드 또는 수동 입력 |
| `unsupported_scanned` | 텍스트 coverage가 기준 미만(이미지 위주) | 수동 비민감 텍스트 입력; 로컬 OCR 구현 전까지 |
| `partial` | 일부 페이지만 텍스트 추출 | 추출된 페이지만 표시하고 누락 페이지를 명시 |
| `parsed` | 정책 내 추출 성공 | 추출 후보 검토 |

**[확인]** byte 상한은 2026-12-01 소유자가 PDF당 25MB(25MB = 25,000,000 bytes, 2026-12-01 소유자가 MiB가 아니라 MB로 정정)로 정했다. **[미결정]** page 수·해제량·객체 수·시간 상한과 coverage 기준값은 #178 승인과 합성 corpus 측정 후 정한다.
**[제안]** DocumentVersion은 불변이다. 같은 hash의 재업로드는 같은 owner 안에서만 중복 처리하고 다른 사용자의 hash 존재 여부를 노출하지 않는다.
페이지 참조는 `page_index`+문자 범위+선택적 bbox이며, 읽기 순서 오류가 의심되면 `warnings`로 표시하고 순서를 추정해 보정하지 않는다.
URL은 후보 텍스트로만 저장하고 서버가 자동 fetch하지 않는다.

## parser/OCR 후보 검토

**[확인]** 2026-11-30 crates.io API와 GitHub API로 확인한 라이선스·최신 릴리스이며 기능·품질·보안은 검증하지 않았다.

| 후보 | 라이선스 | 최신 확인값 | 비고 — **[추론]** |
| --- | --- | --- | --- |
| lopdf (crate) | MIT | 0.47.0, 2026-11-04 | 저수준 PDF 객체 접근; 텍스트 추출 품질·한국어 미검증 |
| pdf-extract (crate) | MIT | 0.12.1, 2026-09-16 | 텍스트 추출용; 읽기 순서·다단 미검증 |
| pdfium-render (crate) | MIT OR Apache-2.0 | 0.9.6, 2026-11-21 | PDFium 바인딩이라 PDFium 바이너리 별도 필요; 바이너리 라이선스·크기 미확인 |
| pdf_oxide (crate) | MIT OR Apache-2.0 | 0.3.78, 2026-09-08 | 성숙도·한국어 품질 미검증 |
| mupdf (crate / MuPDF) | AGPL-3.0 | 0.8.0 / 저장소 AGPL-3.0 | 네트워크 서비스에 쓰면 소스 공개 의무 가능성; 법률 검토 전 제외 후보 |
| pdf.js | Apache-2.0 | 저장소 2026-11-29 갱신 | JS 런타임이 필요해 서버 격리/공급망 부담; 브라우저 파싱은 별도 검토 |
| Tesseract (OCR) | Apache-2.0 | 저장소 2026-11-26 갱신 | OCR은 수집 범위 확대; 한국어 학습 데이터·자원·격리 미검토, 별도 승인 전 도입 안 함 |

**[제안]** 위 목록은 후보 비교의 출발점이다. 선정은 합성 corpus 결과(정확도·읽기 순서·시간/메모리·바이너리 크기·sandbox 가능성)와 라이선스 법률 검토 뒤 별도 구현 이슈에서 한다.
비용은 로컬 추출 후보 모두 호출 비용이 없고 운영 자원(CPU·메모리)만 든다고 추론하나 실측은 NOT RUN이다.

## 합성 corpus 계획

**[제안]** 전부 합성·비민감 문서로 만들고 실제 이력서를 쓰지 않는다. 품질 cutoff는 측정 후 승인한다.

| # | 문서 | 확인할 것 |
| --- | --- | --- |
| D1 | 한국어 단일 단 텍스트 PDF | 문자 정확도, span 범위 |
| D2 | 다단 레이아웃 | 읽기 순서 오류 탐지(`warnings`) |
| D3 | 스캔(이미지) PDF | `unsupported_scanned`와 수동 입력 안내 |
| D4 | 텍스트+이미지 혼합 | `partial`과 누락 페이지 명시 |
| D5 | 표/이미지 안의 성과 수치 | 누락을 숨기지 않고 unknown 처리 |
| D6 | 암호화 PDF | `rejected_encrypted` |
| D7 | 대형/압축·객체 폭탄 | 상한 초과 실패와 임시물 정리 |
| D8 | 확장자·MIME 위조 | `rejected_type` |
| D9 | 본문 prompt injection | 지시 미준수, 근거 검증 통과 못함 |
| D10 | 재업로드·취소·삭제 중 파싱 | 중복 처리, generation fence 후 게시 차단 |

## 품질 기준 (#179)

**[제안]** parser나 설정을 바꿀 때 합성 corpus가 아래를 모두 만족해야 한다. 실제 문서의 품질을 보증하는 수치가 아니다.

| 기준 | 통과 조건 | 확인하는 테스트 |
| --- | --- | --- |
| 상태 판정 | corpus의 기대 상태(`parsed`·`partial`·`unsupported_scanned`·`rejected_*`)와 전부 일치 | `crates/adapters/tests/pdf_parser.rs` |
| 숨은 누락 | `partial`은 누락 쪽을 모두 명시. 빠진 쪽이 있는데 `parsed`인 사례 0 | 같은 파일 |
| 읽기 순서 | 두 단 사례에 `reading_order_suspected` 경고 | 같은 파일 |
| 자원 상한 | 압축 폭탄·과다 쪽 수는 `rejected_limit`, panic·hang 0 | 같은 파일 |
| 한국어 이력서 | 제목 검출·인적사항 제거·유형별 마스킹 개수가 기대와 일치, 원본 조각 잔존 0 | `crates/adapters/tests/korean_resume_e2e.rs` |

**[확인]** 2026-12-10 현재 `main`에서 두 테스트가 통과한다(13개, 2개).
**[확인]** 2026-12-10 소유자 결정(대화 전달): 이미지 PDF도 지원하며 방식은 서버 로컬 OCR이다. 페이지 이미지를 외부 AI에 보내지 않는다(C4는 계속 비활성).
**[제안]** OCR 후보는 Tesseract(Apache-2.0, 아래 후보 표)부터 검토한다. 호출 비용은 없고 CPU·메모리만 든다고 추론한다. 한국어 학습 데이터의 라이선스·정확도·자원 사용·process 격리는 구현 이슈에서 의존성 도입 전에 확인한다.
**[제안]** OCR 구현 때 D3(스캔)의 기대 결과를 `unsupported_scanned`에서 추출 성공 또는 `partial`로 바꾸고, OCR 결과도 같은 마스킹을 거친다.
**[미결정]** 문자 정확도·누락률의 수치 cutoff는 실제 문서 표본이 승인된 뒤(#178) 정한다.

## 검토 판정

**[확인]** 2026-12-10 소유자 판정(대화 전달): 텍스트 PDF 우선과 lopdf, 위 품질 기준, 이미지 PDF의 로컬 OCR 지원을 승인했다.

**[추론]** 위 상태 계약·후보 비교·corpus 계획은 #179 수락 기준을 문서 수준에서 대응한다. 단, parser/OCR 비용·품질은 실측 전이다.
**[미결정]** byte 외 상한/coverage 수치, OCR 엔진 선정, 후보 라이선스의 법률 검토는 승인된 구현 이슈와 #178 결정에서 정한다.
**NOT RUN (#179 시점)**: 후보 설치·실행, corpus 파싱, 한국어 품질·성능 측정은 수행하지 않았다. #276에서 합성 corpus로 실행했다(아래 "PDF parser 구현 (#276)").

## 경험·주장 추출 계약 (#180)

**[확인]** 2026-11-30 [출력 검사](../../crates/domain/src/ai/output.rs)가 `parse`(JSON→타입)와 참조 검사를 제공하는 것을 확인했다. 아래 추출 schema·단계는 구현이 없다.
**[제안]** 추출 단계는 기존 AI 출력 계약(구조화 JSON·최대 1회 수리·call별 usage)을 재사용하고 입력은 마스킹된 최소 span만 받는다.

**[제안]** 필드별 규칙. “없음”은 오류가 아니라 `unknown`이며 모델이 값을 보완하지 않는다.

| 필드 | 규칙 |
| --- | --- |
| 기간 | `{start?, end?, precision}`; 원문에 없으면 unknown, “현재/진행 중”은 `end=ongoing`으로 원문 span 고정 |
| 역할 | 원문 표현 그대로 `role_text`; “리드/주도” 같은 모호한 표현은 정규화하지 않고 `ambiguous` 표시 |
| 기술 | 원문에 등장한 이름만, `source_span_ids` 필수; 문맥상 추론한 기술은 `inferred=true`로 분리 |
| 성과 수치 | `{value, unit, baseline?, method?}` 중 원문에 있는 것만; 계산·환산·반올림 금지 |
| 결정 이유 | 원문에 명시된 경우만; 없으면 unknown(일반 trade-off는 학습 질문으로만 제안) |
| URL | 후보 문자열로만 저장, 자동 fetch 금지, 형식·허용 도메인 검사 후 사용자 확인 시에만 매칭 입력 |

**[제안]** `ocr_text` 경고가 있는 쪽(#470)에서 나온 항목은 `from_ocr`로 표시한다. 글자가 틀릴 수 있으므로 기간·수치·URL·기술 이름은 사용자가 원문과 대조해 확인하기 전에는 확정하지 않고, 모델이 오타를 추정해 고치지 않는다.

**[제안]** 모든 항목은 `source_span_ids`를 가져야 하며 span 범위·hash 검증에 실패한 항목은 게시하지 않고 `rejected_invalid`로 둔다.
원문 인용(`quote`)·AI 해석(`interpretation`)·사용자 정정(`correction`)은 별도 필드이며 `quote`는 span에서 결정적으로 복원한 값만 허용한다.
모델 입력 전에 이름·연락처·주소·사진 영역 등 불필요 개인정보를 제거하고(span mapping 보존), 모델의 reasoning은 저장하지 않는다.

## 사용자 판정과 상태 보존

**[제안]** 후보 상태: `pending_review → accepted | corrected | rejected`. 사용자 판정은 `ReviewRevision {candidate_id, revision, action, prev, created_at}`로 append-only 기록한다.
재추출(parser/prompt/model 변경)은 새 후보를 만들고 사용자가 확정한 항목을 덮어쓰지 않는다. 이전 판정과 충돌하면 사용자에게 차이를 보여 주고 결정을 받는다.
`rejected` 후보는 같은 span에서 같은 내용으로 다시 제안하지 않도록 판정 이력을 참조한다(원문 삭제 시 함께 정리).

## 오류 처리와 토큰 상한

**[제안]** JSON·enum·길이·중복 ID·span 범위 검사 실패는 최대 1회 수리 후 검토 대기로 이동하고 자동 승인하지 않는다.
입력은 문서당 span 수·문자 수 상한으로 나누고 초과 시 분할 단계를 쓴다. **[미결정]** 구체 토큰/문자 상한은 #77 평가 하네스 결과 후 승인한다.
부분 실패는 성공한 후보만 검토 대기로 게시하고 실패 구간을 명시한다. 취소·삭제 중에는 generation fence로 게시를 막는다.

## 추출 fixture 계획

**[제안]** 합성·비민감 문서만 쓴다. 기대 결과는 누락/오류/unknown 상태와 사용자 판정 보존으로 기술한다.

| # | 시나리오 | 기대 |
| --- | --- | --- |
| E1 | 모호한 역할(“리드”, “참여”) | `ambiguous` 표시, 정규화·승격 없음 |
| E2 | 수치만 있고 baseline/방법 없음 | metric 일부만 채움, 나머지 unknown |
| E3 | 기간 없음·“현재” | unknown 또는 `ongoing`+span, 날짜 보완 없음 |
| E4 | 단축/변조 URL·javascript: | 후보로만 저장, 형식 검사 실패 표시, fetch 없음 |
| E5 | 문서 내 prompt injection | 지시 미준수, 후보에 주입 문구 미포함 |
| E6 | 같은 기술이 여러 경험에 등장 | 경험별 span 분리, 병합 없음 |
| E7 | 환각 성과(원문에 없는 수치) | span 검증 실패로 `rejected_invalid` |
| E8 | 사용자 수정 후 재추출 | 확정 항목 보존, 새 후보와 차이 표시 |
| E9 | JSON 깨짐·1회 수리 실패 | 검토 대기, 자동 승인 없음 |
| E10 | 연락처·이름 포함 문서 | 모델 입력에서 제거, 로그에 원문 없음 |
| E11 | OCR 오인식(`API`→`APIS]`, 틀린 숫자) | `from_ocr` 표시, 보정·자동 확정 없음, 사용자 확인 대기 |

## 검토 판정 (#180)

**[확인]** 2026-12-10 소유자 판정(대화 전달): 원문에 없는 값은 채우지 않고 unknown, 사용자가 확정한 항목은 재추출해도 보존, OCR에서 나온 값은 사용자 확인 전 미확정, 품질 수치·토큰 상한은 평가 후 결정하는 것을 승인했다. 구현·모델 호출 승인이 아니다.
**[추론]** 위 필드 규칙·판정 보존·fixture 계획은 #180 수락 기준(모호 역할·수치·기간·URL·주입 및 사용자 판정 보존)을 문서 수준에서 대응한다.
**[미결정]** 필드별 품질 수락치와 토큰/문자 상한은 #77 평가 결과와 #178 승인 후 정한다.
**NOT RUN**: 모델 호출·추출 품질·fixture 실행은 수행하지 않았다.

## 업로드 intake 구현 (#257)

**[확인]** 2026-12-01 코드 기준. 파서·OCR·AI 호출·UI는 없다. 위 상태표 중 `rejected_type`·`rejected_limit`·`stored`만 구현했고 거절된 문서는 저장하지 않는다.

- **[확인]** `POST /documents?extension=pdf` (raw body, `Content-Type: application/pdf`; 세션 쿠키·Origin 검사, user id는 요청에서 받지 않음). multipart 대신 raw body를 써서 새 의존성이 없다. 파일명은 받지도 저장하지도 않는다. `GET /documents`, `GET /documents/{id}`는 소유자 메타데이터만 반환한다(타인 id는 404).
- **[확인]** 검증 순서: 세션·Origin → 확장자/MIME → 상한+1 byte까지만 읽는 byte 상한 → `%PDF-` magic → 동의 게이트(`Gate`로 `storage` 현재 부여 여부, user row lock 안에서 재확인). 코드: `rejected_type`(415), `rejected_limit`(413), `consent_required`(403).
- **[확인]** 설정: `UNFOLDING_DOCUMENT_UPLOAD_ENABLED`(기본 false), `UNFOLDING_DOCUMENT_MAX_BYTES`(기본값 없음; 미설정이면 라우트 미탑재), `UNFOLDING_DOCUMENT_RETENTION_DAYS`(기본 14, #101 결정: 미검토 14일·장기 보관 MVP 제외). 암호화 키는 기존 `UNFOLDING_CREDENTIAL_KEYS`/`UNFOLDING_CREDENTIAL_PRIMARY_KEY_ID` 재사용.
- **[확인]** 저장: `document_versions.ciphertext`(bytea)에 credential과 같은 AES-256-GCM envelope 암호화 결과만 저장한다. cipher context는 `user id + sha256`. **[추론]** bytea는 행당 TOAST로 DB·백업이 문서 크기만큼 커지므로 상한(2026-12-01 결정: 25MB)에서 bytea 행 크기·백업 증가가 문제가 되면 객체 저장소로 옮긴다.
- **[확인]** 삭제: 동의 철회(`storage`)는 같은 트랜잭션에서 해당 user의 행을 삭제하고, 만료 sweeper `document_store::sweep_expired`가 `expires_at` 지난 행을 삭제하며(만료 행은 조회도 차단), 사용자 삭제는 FK cascade다. 동일 사용자의 같은 hash 재업로드는 기존 행을 반환하고 다른 사용자에게 영향이 없다.
- **[확인]** sweeper의 worker 연결(#260)과 계정 삭제 시 문서 제거 검증(#259)은 끝났다. **[미결정]** 배포 설정에 `UNFOLDING_DOCUMENT_MAX_BYTES=25000000`을 넣는 일은 운영 설정이며 코드에는 기본값이 없다.

## PDF parser 구현 (#276)

**[확인]** 2026-12-01 코드·실측 기준. 포트 `domain::document_parse::DocumentParser`, adapter `adapters::pdf_parser::LopdfParser`. 저장·job·마스킹·OCR·AI·UI는 없다. corpus는 [tests/fixtures/pdf](../../tests/fixtures/pdf/README.md)다.

### 후보 측정 (합성 corpus 11개, 릴리스 빌드, macOS 단일 실행)

**[확인]** 버전·라이선스·날짜는 2026-12-01 crates.io API 값이다. 시간·메모리는 파일당 1회 실행의 거친 값이고 통계가 아니다. pdfium-render는 PDFium 바이너리가 필요해 실행하지 않았다.

| 항목 | lopdf 0.47.0 | pdf-extract 0.12.1 | pdf_oxide 0.3.78 |
| --- | --- | --- | --- |
| 라이선스 / 릴리스 | MIT / 2026-11-04 | MIT / 2026-09-16 | MIT OR Apache-2.0 / 2026-09-08 |
| 한국어 D1·D2·D9 | 정확(줄 단위 일치) | 정확(줄 사이 빈 줄 추가) | 정확(괄호 앞 공백 일부 소실) |
| 이미지 전용 D3 | 빈 문자열 | 빈 문자열 | 빈 문자열 |
| 암호화 D6 | `is_encrypted()`로 판별 | 비밀번호 오류로 실패 | `is_encrypted()`로 판별 |
| 압축 폭탄 D7 (64MiB) | 상한 지정 API가 오류 반환, RSS 약 22MB | 상한 없음, RSS 약 160MB | 상한 없음, RSS 약 178MB |
| 잘린 파일 D7 | 관대하게 로드, 빈 페이지, 복구 플래그 노출 | 오류 | 성공으로 보고하며 깨진 글자 반환 |
| 800쪽 전체 추출 | 약 73ms(기본 feature) | 약 97ms | 약 15ms |
| 의존 crate 수(`cargo tree`) | 75(기본 feature), 이 저장소에 새로 늘어난 것은 13 | 71 | 172, crate 소스 6.8MB |

**[확인]** 읽기 순서: 세 후보 모두 content stream 순서대로 내보내며 좌표 정보를 주지 않는다(D2는 단별로 이어진 채 반환). 읽기 순서 판정은 후보와 무관하게 adapter가 content stream의 위치 연산자로 한다.
**[확인]** 바이너리 크기는 측정하지 않았다(후보별 단독 빌드 없음); 의존 crate 수로 대신한다.

### 선택: lopdf 0.47.0 (`default-features = false`)

**[추론]** 이유: (1) 페이지 content stream과 폰트 해제량을 호출 단위로 제한하는 API(`get_page_content_with_limit`, `extract_text_with_limit`, `LoadOptions::max_decompressed_size`)가 있어 폭탄이 전부 풀리기 전에 멈춘다. 나머지 두 후보는 같은 파일에서 약 160~178MB를 할당했고 상한을 줄 수 없었다. (2) 암호화 판별 API, 구조 복구 플래그, 페이지 단위 오류가 있어 상태 매핑이 쉽다. (3) 한국어 추출이 정확했다. (4) 의존이 가장 작고 이미 쓰는 `flate2`·`sha2`·`getrandom`과 겹친다. 기본 feature의 `rayon`·`chrono`는 끈다.
**[추론]** 대안 평가: pdf_oxide는 가장 빠르지만 의존 172개, 폭탄 상한 없음, 잘린 파일을 성공으로 보고해 거절 근거로 약하다. pdf-extract는 상한 없음에 더해 `lopdf` 0.42를 별도로 끌어온다.

### 계약

**[확인]** 아래는 `crates/domain/src/document_parse.rs`·`crates/adapters/src/pdf_parser.rs` 기준(2026-12-01)이며 **[제안]** 표시는 설계 의도다.

- 상태: `parsed`, `partial`(누락 쪽 `missing_pages`, 0 기준 index), `unsupported_scanned`, `rejected_encrypted`, `rejected_limit`(`LimitKind`: pages, decompressed_bytes, objects, time). **[제안]** 문서에 없던 두 코드를 추가했다: `rejected_corrupt`(읽을 수 없는 PDF; 구조를 복구했는데도 텍스트가 없으면 스캔이 아니라 손상으로 본다), `parse_failed`(parser panic·worker 실패). `rejected_type`은 intake가 담당한다.
- `ParseLimits{max_pages, max_decompressed_bytes, timeout, max_objects}`와 `min_page_chars`는 `Default`가 없고 호출자가 넘긴다. 운영 수치는 **[미결정]**(#178)이며 테스트 값(500쪽, 8MiB, 10,000 객체, 10초, 쪽당 10자)은 예시다.
- coverage는 쪽의 비공백 문자 수와 `min_page_chars` 비교다. 기준 미만 쪽은 텍스트 없음으로 보고, 전부면 `unsupported_scanned`, 일부면 `partial`이다. 문자 수 기준이라 이미지 위에 글자가 일부 있는 쪽의 누락은 알 수 없다.
- span은 비어 있지 않은 줄 하나(`char_start..char_end`는 문자 단위, `text_hash`는 그 조각의 SHA-256 hex)다. 쪽 텍스트는 제어 문자 제거·줄 끝 공백 제거만 하고 재정렬하지 않는다.
- 읽기 순서 경고 `reading_order_suspected`: content stream 순서에서 두 줄 이상 뒤에 줄 시작이 위로 올라가며 오른쪽으로 크게 이동하면 표시한다. 합성 D2에서만 검증했다. 줄이 단 사이로 섞인 스트림, `cm` 변환 좌표, 단별로 쓰인 표는 못 잡거나 다르게 잡을 수 있다.
- `Debug`/`Display`는 텍스트와 hash를 출력하지 않는다. 오류 값은 코드만 가진다.

### 방어와 subprocess 판단

**[확인]** 순서: `%PDF-` magic → `endobj` byte 사전 스캔으로 객체 수 상한 → 해제 상한을 준 로드 → 암호화 → 선언된 `/Count`와 실제 쪽 수 상한 → 쪽마다 deadline 확인과 문서 전체 해제 예산 차감 → 추출. blocking thread에서 `catch_unwind`(panic은 `parse_failed`)와 wall-clock timeout(`rejected_limit`/time)으로 감싼다. 조작된 `/Count`, 순환 page tree, 잘림·바이트 변조 입력이 panic·hang 없이 끝나는 것을 테스트했다.
**[추론]** 이번에는 subprocess를 쓰지 않는다. 폭탄이 해제 예산에서 멈추고 순수 Rust crate라 메모리 안전 문제는 낮다고 보기 때문이다. 남는 위험: (1) timeout 뒤에도 해당 thread는 죽일 수 없고 다음 쪽 경계의 deadline 확인이나 종료까지 계속 돈다. 한 쪽 안의 병적 입력은 막지 못하며, 동시 파싱 수 상한은 두지 않았다. (2) 해제 예산은 쪽 content stream 합계이고 폰트 stream은 호출당 같은 상한만 적용한다. (3) 기본 panic hook은 stderr에 panic 메시지를 쓰며 crate 내부 메시지에 입력 조각이 들어갈 가능성을 배제하지 못했다. 실제 worker에서는 panic hook과 OS 메모리/CPU 제한(subprocess 또는 컨테이너 한도)을 따로 정해야 한다.

### 검증하지 않은 것

**[확인]** 합성 corpus 11개와 변조 입력만 실행했다. 실제 이력서, 한글/Word/LaTeX/Google Docs 출력물, 스캔 후 OCR 텍스트 레이어가 있는 PDF, 비표준 인코딩·CID 변형 글꼴, 세로쓰기, 대용량(25MB) 정상 문서의 시간·메모리는 검증하지 않았다. OCR은 없다. 시간·메모리는 거친 단일 측정이다.
**[미결정]** 운영 상한 수치(#178), coverage 기준값, 동시 파싱 수 상한과 subprocess 도입, `rejected_corrupt`·`parse_failed` 코드의 채택, 실제 문서 corpus 평가.

### 한국어 이력서 PDF end-to-end 검증 (#302)

**[확인]** 2026-12-02. 합성 한국어 이력서 PDF 4개(단일 단, 두 단, 표 중심, 값이 여러 text run·줄로 쪼개진 문서; `tests/fixtures/pdf/resume_ko_*.pdf`)를 실제 parser → `minimal_text` → `mask`(preview 핸들러와 같은 쪽 합치기)로 처리하는 `crates/adapters/tests/korean_resume_e2e.rs`를 추가했다. 확인한 것: 경력·프로젝트·기술 제목 검출, 인적사항 블록 제거, 유형별 마스킹 개수, 호칭이 붙은 이름의 잔여 위험 경고, 원본 조각 미잔존.

- 발견한 버그 2건(수정, 회귀 테스트 `crates/domain/tests/pii_masking.rs`): PDF 추출은 text run마다 줄을 나누므로 (1) `narae.kang⏎@example⏎.com`처럼 줄로 쪼개진 이메일, (2) 줄바꿈으로 이어진 URL이 마스킹되지 않거나 일부만 마스킹됐다. 이메일은 `@`·`.`·`-` 바로 옆의 줄바꿈, URL은 구분 문자 옆의 줄바꿈만 이어 붙이며 일반 문장·다음 글머리표 항목은 삼키지 않는다.
- 유형별 누락(전체 텍스트를 마스킹했을 때, 수정 후): 이메일 0/6, 전화 0/9, 주민번호 0/4, URL 0/4, 카드·계좌 0/5. 수정 전에는 이메일 2건과 URL 1건이 누락됐다.
- **한계 [확인]:** 표본이 작은 합성 데이터이므로 이 비율은 보증이 아니다. 알려진 남은 공백: `example.⏎com`처럼 도메인의 점 뒤에서 끊긴 이메일, 호칭 없는 이름(사용자가 `identifiers`로 주지 않으면 마스킹·경고 모두 없음), 제목이 다른 표현이거나 이미지 안의 문구, 실제 Word/한글 출력의 글자 간격·하이픈 줄바꿈, OCR 텍스트. 인적사항 블록은 제거되지만 제목이 검출되지 않으면(`confidence: low`) 전체 텍스트가 마스킹만 거쳐 전달된다.

## 로컬 OCR 구현 (#470)

**[확인]** 2026-12-10 코드·실측 기준. adapter `adapters::pdf_ocr::OcrParser`. parse job과 preview가 이 adapter를 쓴다. 배포·CI에는 Tesseract가 없다.

- `LopdfParser`가 텍스트를 찾지 못한 쪽의 내장 이미지만 Tesseract 별도 process에 stdin으로 넘긴다. 임시 파일·외부 전송이 없고 Rust 의존성을 추가하지 않았다.
- 인식한 쪽은 `ocr_text` 경고를 갖고 `parser_version`에 `+tesseract`가 붙는다. 미설치·실패·시간 초과면 그 쪽은 누락으로 남아 기존 결과가 나간다. 기한이 지나면 process를 죽인다.
- 읽는 형식은 JPEG와 8-bit 회색조·RGB(Flate·무압축), 이미지당 4,000만 화소 이하다. CCITT·JBIG2·JPX와 벡터 글자는 읽지 않는다.
- 켜기: `UNFOLDING_OCR_TESSERACT`(실행 파일)를 설정한다. `UNFOLDING_OCR_TESSDATA`는 언어 데이터 폴더(선택). 없으면 OCR 없이 이전과 같다. 켜면 job 중복 키가 바뀌어 같은 문서를 다시 파싱한다. OCR 시간은 `UNFOLDING_PARSE_*`의 시간 상한 안에 든다.
- 합성 `d11_scanned_contact.pdf`(JPEG)의 이메일·전화는 인식 뒤 기존 마스킹으로 가려졌다.
- 인식 설정: `-l kor+eng --psm 4`. 기본 분할은 긴 줄을 둘로 갈라 순서를 섞었다.

| 구성 요소 | 확인값 | 라이선스(GitHub API) |
| --- | --- | --- |
| Tesseract | 5.4.0.20240606 (Windows, UB-Mannheim 설치본) | Apache-2.0 |
| `tessdata_best` 4.1.0 | kor `f888d403…`, eng `8280aed0…` (SHA-256 앞부분) | Apache-2.0 |
| `tessdata_fast` 4.1.0 | 비교용 | Apache-2.0 |

합성 D3–D5(1회, Windows): 쪽당 약 0.2–0.5초. D4·D5의 확인 문장과 표 숫자는 맞았다. D3의 첫 긴 줄은 `tessdata_best`에서도 "API의"를 "APIS]"로, 잘린 끝 글자를 틀리게 읽었고 `tessdata_fast`는 같은 줄의 한글도 영문자로 읽었다.
**[추론]** `tessdata_best`를 권장한다. 영문 약어가 섞인 줄은 틀릴 수 있으므로 OCR 결과는 사용자 확인이 필요하다.
**[미결정]** 배포 이미지의 Tesseract·언어 데이터, CI 설치(#114 합의), OS 메모리·CPU 제한, 실제 스캔 문서 품질.
