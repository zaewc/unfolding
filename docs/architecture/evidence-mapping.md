# Evidence Mapping — 경험 주장과 코드의 관계

> **[제안]** 상태 Proposed. 코드의 존재·작성 기여·정량 성과·실제 이해도는 다른 증거 축이다.
> **[확인]** 2026-11-29 [기존 근거 계약](repository-analysis.md)·[도메인](domain-model.md)·[출력 검사](../../crates/domain/src/ai/output.rs)를 확인했다. 경험 EvidenceLink 구현은 없다.
> **[미결정]** #183 검증 축·기여/측정 수락 기준, #185 무효화, #178 개인정보 정책. 설계 문서 병합은 검증 완료가 아니다.

## 배경과 문제 / 목표 / 비목표

**[제안]** “가상 스크롤을 직접 구현해 렌더링 성능을 개선했다”는 문장에는 구현·기여·성과가 함께 있다.
한 파일에서 overscan 로직을 발견했다고 이 전체 주장을 사실로 승인할 수 없다.
목표는 주장 분해·근거 provenance·미확인/상충·사용자 정정이며, 저자 독점 판정·채용용 인증·저장소 코드/benchmark 실행은 비목표다.

## 기능 요구사항 / 독립 검증 축

**[제안]** 아래 여섯 용어를 단일 순서형 점수로 합치지 않는다. 한 주장에 자기보고·코드 관찰·미확인 기여가 동시에 존재할 수 있다.

| 상태/표식 | 의미 / 허용 조건 |
| --- | --- |
| Self-reported | 문서/사용자 주장과 원문 span·검토 revision; 사실 검증이나 저자 판정 아님 |
| Repository-observed | 특정 SHA의 소스에서 관련 구현/선언을 관찰; 호출·정적 구조와 실행 사실 구분 |
| Contribution-attributed | commit/PR·provider actor ID·당시 identity 연결·귀속 방법/한계를 가진 기여 근거; 공동 작업/대리 commit 불확실성 표시 |
| Evidence-supported | 분해한 명제의 수락 조건을 근거가 충족함; 어떤 명제인지와 방법/범위를 명시, 전체 역량 인증 금지 |
| Unverified | 필요한 근거 없음·접근 불가·측정 미제공·검토 전; 틀림/부족한 실력과 동일시하지 않음 |
| Conflicting | 근거/자기보고/사용자 정정 간 충돌; 충돌 항목을 함께 보여주고 평균 점수로 숨기지 않음 |

## 제안 설계 / 스키마와 책임

**[제안]** 입력은 owner·검토된 ClaimRevision·사용자 확인 MatchRevision·권한 있는 snapshot·허용 artifact다.
`EvidenceLink {id, owner_user_id, claim_revision, match_revision, evidence_kind, reference_ids[],
axes:{self_report,repository_observation,attribution,claim_support,conflict}, method_version, checked_at,
limitations[], generation, freshness}`를 후보 계약으로 둔다. 각 축은 상태·사유·근거를 갖고 저장 스키마는 #183에서 검토한다.
문서 참조는 DocumentSpan, 소스는 기존 CodeReference, 기여/측정은 provenance 있는 typed artifact로 구분한다.
Analysis의 불변 snapshot을 수정하지 않고 Profile/Evidence 논리 모듈이 검증된 참조를 연결한다. 기존 공통 모델을 복제하지 않는다.
사용자 annotation은 원문/AI 후보/검증 판정과 별도로 남기며 수용/정정/기각 이력에 revision을 둔다.

## 예시 / 근거 수락 규칙

| 분해한 명제 | 필요한 근거 — **[제안]** |
| --- | --- |
| 가상 스크롤 구현 존재 | 가시 범위 계산·DOM 렌더 범위·scroll 처리·overscan 관련 소스/테스트 범위. 라이브러리명/manifest만으로 직접 구현 단정 금지 |
| 특정 사용자가 구현에 기여 | 실제 변경 commit/PR·actor 연결·리뷰/공동 작업 맥락; repo 접근·이메일 일치·계정명만으로 귀속 확정 금지 |
| N% 성능 개선 | baseline/변경 revision·측정 방법·환경/입력·반복/변동·단위·artifact 출처. 측정 파일 존재와 수치의 재현 검증을 구분 |
| 기술 선택 이유 | 당시 ADR/설계/PR 설명 등 명시 기록; 없으면 일반 trade-off와 학습 질문으로 제안 |
| 관련 개념 이해 | 해당 버전 AssessmentAttempt의 서버 판정; 코드/commit/성과 자료로 Verified를 대체하지 않음 |

**[제안]** 테스트 코드 발견은 실행 통과 증거가 아니다. 정적 호출 관계는 실제 요청 trace가 아니다.
사용자 업로드 benchmark/스크린샷은 먼저 자기보고 artifact이며 원본·측정 조건·무결성·맥락을 검토하기 전 정량 성과를 확정하지 않는다.
재현이 필요한 경우 이번 분석의 비실행 경계를 넘어가므로 별도 격리 연구 이슈·권한/보안 검토가 필요하다.
작성자 필드는 자기신고·대리/공동 commit 가능성을 갖는다. PR/commit을 연결해도 “단독 구현”으로 확대하지 않는다.

## 비기능 / 검증·AI·실패 처리

**[제안]** 결정적 검사=owner/현재 권한·snapshot/범위/hash·ref 종류·revision·허용 artifact·정책. 의미 적합성은 별도 단계다.
AI는 관련 근거 후보·명제 분해·대안 해석만 제안하고 귀속/수치/숙련도의 최종 사실 판정을 쓰지 않는다.
기존 출력 schema·허용 참조·최대 1회 수리·call별 usage를 재사용한다. 의미 검증 실패나 상충은 검토 대기이며 전체 주장을 자동 승인하지 않는다.
권한/범위/삭제 실패는 게시 차단, 일시 요청 실패는 해당 단계만 재시도, 미해결 동적 경로는 unknown 경계로 둔다.
진행 상태는 근거 수집·검사·검토를 분리하고 사용자 취소 시 job fence/generation과 함께 산출물 게시를 막는다.
실제 공급자 호출·코드 실행·정량 검증은 이번 기획에서 수행하지 않았다.

## 캐시 / 증분 / provenance

**[제안]** 키=owner+project 권한 generation+claim/match revision+참조 집합 hash+snapshot+method/schema/prompt/model version.
동일 project의 기존 분석 결과를 재사용하되 다른 사용자 사이의 코드/응답 캐시를 공유하지 않는다.

| 변경 | 무효화/보존 계약 |
| --- | --- |
| 문서 교체/주장 정정 | 해당 명제·link·후속 추천 재검토; 원문/사용자 판정 이력과 다른 독립 근거 보존 |
| 매칭/scope 변경 | 종속 link 재검증; 과거 확인 commit을 새 repo/SHA로 몰래 교체하지 않음 |
| 코드 push/삭제/rename | 기존 #61–#64 영향 범위를 소비, 새 snapshot 근거 검증 후 새 link revision; 이전 평가 이력 보존 |
| 기여/측정 artifact 정정 | 해당 축만 재검토, 연쇄 추천/설명 stale; 근거 철회가 다른 축의 사실을 자동 증명/반증하지 않음 |
| parser/prompt/model/method 변경 | 해당 단계 결과·하위 투영 stale, 동일 SHA만으로 의미 해석 재사용 금지 |
| 동의/접근 철회·문서/계정 삭제 | 즉시 열람/추천/게시 차단, 역참조 link·캐시·파생물 정리 및 tombstone; stale 안내만으로 접근 허용 금지 |
| Assessment 갱신 | 원 Attempt·당시 Verified 보존, 현재 검증 필요를 별도로 계산; 코드 변경만으로 자동 실패 처리 금지 |

**[제안]** 여러 repo의 근거는 각자의 immutable ref·권한을 유지한다. graph 통합을 위해 서로 다른 SHA를 한 snapshot으로 위조하지 않는다.
수집/검증/method·정정 판정과 연결 계보를 기록하되 로그에는 주장/코드 원문·PII·reasoning을 넣지 않는다.

## 대안 / trade-off / 의존성

**[제안]** 단일 Verified 배지는 간단하지만 구현·기여·수치를 혼동시킨다. 복수 축은 설명 부담이 있으나 오해를 줄이므로 제안한다.
AI confidence를 증거 점수로 쓰는 대안은 제외한다. 근거 설명·필수 조건·사용자 검토가 우선이다.
추가 commit/PR/benchmark 수집은 비용·권한 범위를 늘린다. 초기에는 허용된 최소 자료와 미확인 상태를 제공한다.
#177/#178·#181/#182 및 기존 #37/#43/#44 이후 #183, 이어 #184/#185/#188/#189에서 소비한다.

## 위험 / 수락 기준 / 미결정

**[제안]** 수락 fixture는 구현만 존재/기여 없음·manifest-only·공동 작업·이메일 위조·수치 자료 없음·상충 측정·잘못된 SHA/범위·근거 삭제·철회 중 job·구버전 Verified를 포함한다.
각 명제에 어떤 축이 확인/미확인/상충인지 설명하고, 접근 차단과 평가 이력 보존을 동시에 검증해야 한다.
**[미결정]** #183 명제별 수락 조건·기여 identity 증거·측정 검토 수준, #185 변경/삭제 lineage 성능, #178 보관/권한 확대 범위.
실제 기여 귀속 정확도·수치 재현·대규모 무효화 성능은 NOT RUN이다.
