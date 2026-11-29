# Developer Knowledge Profile — 경험에서 출발하는 학습

> **[제안]** Repository Intelligence 위에 사용자 단위 경험·코드 근거·평가·심화 학습을 연결한다. 초기 기획이며 기능 구현이 아니다.
> **[확인]** 2026-11-29 소유자 요청과 [Epic #173](https://github.com/zaewc/unfolding/issues/173)을 기준으로 작성했다. 기존 MVP를 대체하지 않는다.
> **[미결정]** 도메인/정책 승인은 #177/#178, 실제 보관·전송은 #101/#99 및 문서 개인정보 범위의 추가 승인이 필요하다.

## 배경과 문제

**[제안]** 한 저장소의 기능을 설명하는 기존 학습 루프를 유지하면서, 여러 프로젝트에서 쌓인 경험을 연결한다.
문서의 자기보고를 실제 코드·작성 기여·측정 결과·이해도와 혼동하지 않고 학습의 출발점으로 삼는다.

## 현재 상태와 출처

**[확인]** 2026-11-29 `a34d80d`의 아래 파일과 GitHub 이슈를 확인했다. 코드를 읽은 결과이며 이번 작업에서 실행·운영 검증은 하지 않았다.

| 구분 | 확인한 상태 / 근거 |
| --- | --- |
| 구현: 사용자·세션 | [users/sessions](../../crates/adapters/migrations/20261128120000_create_users_and_sessions.sql)는 ID·시각/세션만, 이력서·지식 프로필 필드 없음 |
| 구현: 로그인·연동 경계 | [auth.rs](../../crates/app/src/auth.rs)의 로그인/세션/로그아웃, [github_identities](../../crates/adapters/migrations/20261128140000_create_github_identities.sql); 설치 저장소 접근은 별도 |
| 구현: 작업·AI 기반 | [worker](../../crates/app/src/worker.rs), [jobs](../../crates/adapters/src/jobs.rs), [AI port](../../crates/domain/src/ai/mod.rs), [JEB adapter](../../crates/adapters/src/ai/mod.rs), [출력 검증](../../crates/domain/src/ai/output.rs) |
| 구현 연결 한계 | [main.rs](../../crates/app/src/main.rs)의 worker Registry는 비어 있다. 큐 존재를 분석·레슨 종단 동작으로 해석하지 않음 |
| 부분 기반 | [inventory](../../crates/domain/src/analysis/extraction/inventory.rs)·[증분 판단](../../crates/domain/src/analysis/incremental/decision.rs) 파일은 있으나 [domain exports](../../crates/domain/src/lib.rs)는 `ai`만 공개; 종단 분석 미확인 |
| 구현: 웹 기반 | [screens.tsx](../../apps/web/app/screens.tsx)는 로그인·빈 Dashboard, [토큰](../../apps/web/app/tokens.css)은 SUIT·light/dark; Atlas 렌더 컴포넌트 없음 |
| 기존 계획 | #30/#31/#33 저장소 연결·수집, #35–#44 분석, #48–#58 경로/평가, #61–#67 증분/보안, #170 공간 설계 |
| 신규 제안 | 문서 수집·경험/주장·확인 매칭·귀속 근거·사용자 지식 투영·진단 기반 개인화; 새 DB·API는 아직 없음 |

## 목표 / 비목표

**[제안]** 목표는 사용자가 자신의 경험을 검토·정정하고, 관련 코드에서 개념을 발견하여 진단·심화 학습으로 이동하는 것이다.
개인 계정 프로필(로그인·표시)과 학습 목적의 지식 프로필(경험·목표·학습 근거)을 구분한다.
이번 범위는 설계·타당성 검토·이슈다. 채용 평가·이력서 첨삭·기여도 순위·코드 실행·production 변경·provider 교체는 비목표다.
Career Intelligence는 #190의 선택 연구이며 핵심 루프나 출시 선행 조건이 아니다.

## 기능 요구사항

| ID | 요구 / 수락 방향 — **[제안]** |
| --- | --- |
| DK01 | PDF 이력서/포트폴리오를 동의 후 수집하고 파싱 품질·미지원 페이지를 표시; DOCX/Markdown은 후속 adapter 후보 |
| DK02 | 프로젝트·기간·역할·기술·기능·문제 해결·최적화·의사결정·성과·URL을 원문 위치와 함께 후보로 추출 |
| DK03 | 사용자 수용·수정·삭제, 문서 교체 이력과 검토 revision 보존; 추출 결과를 자동 확정하지 않음 |
| DK04 | 명시 URL·접근 가능한 GitHub 목록·이름/README/기술/구현·수동 지정을 활용해 후보를 제시하고 사용자가 SHA/범위를 확인 |
| DK05 | 경험↔여러 저장소, 한 monorepo↔여러 경험을 지원; 팀/조직/접근 불가·삭제·비공개 상태를 구분 |
| DK06 | 자기보고·구현 관찰·작성 기여·측정 성과·상충/미검증을 독립 근거로 탐색; 소스 존재로 저자/숙련도 확정 금지 |
| DK07 | 사용자 기술/개념에서 여러 프로젝트 사례·코드·관련 학습으로 이동하고 기존 모듈/평가 버전을 재사용 |
| DK08 | 경험·코드 관찰·학습·진단 수행·평가 확인·추천·미확인을 분리; 미진단은 결핍 판정이 아님 |
| DK09 | 경험 기반 원리·대안·trade-off·현재 한계를 학습하고 평가·복습으로 지식 상태 갱신 |
| DK10 | 문서/매칭/코드/평가 변경의 영향만 stale 처리하고 과거 평가·정정·근거 계보를 보존 |

## 비기능 요구사항

**[제안]** 사용자/프로젝트 권한 격리, 파생물까지 삭제, 버전 고정 provenance, 단계별 취소·부분 실패·비용 상한이 필수다.
화면은 #170 공간 탐색·안정 배치·목록 대안·키보드/좁은 화면 동등 기능을 따른다. 대규모 그래프는 국소 투영만 읽는다.
크기·품질·지연·일일 비용의 출시 수치는 측정과 소유자 승인 전 확정하지 않는다.

## 제안 설계 / 대안과 trade-off

**[제안]** 업로드→결정적 파싱→경험 후보→후보 repo→사용자 확인→기존 분석→근거 연결→지식 투영→진단→심화 학습.
각 단계는 입력 버전·허용 참조·현재 권한·작업 generation을 확인한다. 임의 URL 방문/모델 생성 코드는 실행하지 않는다.
[도메인 확장](../architecture/developer-knowledge-graph.md)과 [개인정보 통제](../security/developer-data-privacy.md)를 기본 경계로 한다.
수동 경험 입력만 제공하는 대안은 문서 위험·비용이 작지만 출처 추적 입력 부담이 크다. 초기 미지원 PDF 복구 경로로 유지한다.
문서 전체를 AI에 보내는 대안은 간단하지만 개인정보·비용·레이아웃 오독 위험이 커 기본으로 채택하지 않는다.
평가 없이 경력/코드로 숙련도를 산출하는 대안은 채택하지 않는다.

## 의존성과 권장 순서

**[확인]** 기존 로드맵은 [GitHub milestones](https://github.com/zaewc/unfolding/milestones)와 이슈에 있으며 별도 roadmap 파일·ADR 작성 규칙은 발견하지 못했다(2026-11-29 파일 목록 확인).
**[제안]** M0–M7을 재번호화하지 않는다. A Repository Intelligence=M2/M3, B Interactive Exploration=M4/M5+#170 검토와 대응한다.
M6/M7 기반과 정책 게이트 이후 C Profile→D Evidence-based Personalized Learning→E Career 연구를 후속 마일스톤에서 검토한다.
[Post-MVP 마일스톤](https://github.com/zaewc/unfolding/milestone/9)은 작업 정리이며 개발 착수·출시 약속이 아니다.
세부 선행 관계·14개 후속 이슈는 Epic #173을 정본으로 둔다. 기존 #113/#114 담당 범위와 공통 파일 소유권을 변경하지 않는다.

## 위험과 수락 기준

**[제안]** 위험은 문서 PII·잘못된 repo 연결·공동 기여 오인·측정 없는 성과·개념 오병합·과금 모호성이다.
수락은 합성 corpus에서 추출/매칭 근거·사용자 정정·권한 회수/삭제·버전 변경·미진단 상태를 검증하는 것이다.
초기 문서 PR은 기획 전달만 완료한다. 기능 착수에는 #177/#178 결정, 공급자/보관 게이트, 파서 선택·품질/예산,
기존 분석/평가 계약, 구조와 fixture 프로토타입 소유자 검토, 구현 단위 이슈가 필요하다.

## 미결정 질문

**[미결정]** #177: 개념 동등성·평가 이관 정책과 경험 다대다 정체성. #178: 문서별 보관/삭제 기한·허용 외부 전송·업로드/페이지 제한.
#179: parser/OCR·시각 레이아웃 지원 범위. #181: 매칭 신뢰등급과 재확인 정책. #188: 진단 문항·숙련도 최신성 기준.
초기 제안 수락은 제품 전체 구현이나 실제 개인정보 처리 승인을 뜻하지 않는다.

## 세부 설계 연결

**[제안]** [문서 수집](../architecture/document-ingestion.md) → [매칭](../architecture/repository-matching.md) →
[근거 연결](../architecture/evidence-mapping.md) → [개인 Atlas](../design/developer-knowledge-atlas.md) →
[진단·심화 학습](../design/personalized-learning.md)을 검토한다. 세부 계약도 Proposed이며 검토 게이트를 유지한다.
