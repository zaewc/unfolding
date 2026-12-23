# Evidence Mapping — 경험 주장과 코드의 관계

> **[제안]** 상태 Proposed. 코드의 존재·작성 기여·정량 성과·실제 이해도는 다른 증거 축이다.
> **[확인]** 2026-11-29 [기존 근거 계약](repository-analysis.md)·[도메인](domain-model.md)·[출력 검사](../../crates/domain/src/ai/output.rs)를 확인했다. 경험 EvidenceLink 구현은 없다.
> **[제안]** #183: 축별 state 집합·정정 이력·fixture F1–F10을 문서화했다(실행 NOT RUN).
> **[미결정]** 기여 identity 증거 범위, #185 무효화, #178 개인정보 정책. 설계 문서 병합은 검증 완료가 아니다.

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

## 세부 계약 / 축 상태 / 정정 이력 (#183)

**[제안]** 각 축은 `{state, reason_code, evidence_refs[], method_version, checked_at}`를 갖고, 상태는 축마다 닫힌 집합이다.
축 사이 상태를 합성하는 필드(총점·종합 배지)는 계약에 두지 않는다.

| 축 | 허용 state | 비고 |
| --- | --- | --- |
| self_report | `stated` / `retracted` | 원문 DocumentSpan과 검토 revision 필수 |
| repository_observation | `observed` / `not_observed` / `out_of_scope` | `observed`는 같은 snapshot의 CodeReference만; 정적 관찰과 실행 사실 구분 |
| attribution | `attributed` / `partial` / `unknown` / `unavailable` | `partial`=공동·대리·리뷰만; 이메일/계정명 일치만으로 `attributed` 금지 |
| claim_support | `supported` / `insufficient` / `unmeasured` | 명제별 수락 조건 충족 여부; 수치는 측정환경·방법·baseline·artifact가 모두 있어야 `supported` |
| conflict | `none` / `open` / `resolved_by_user` | `open`이면 충돌 항목을 함께 노출하고 다른 축을 덮어쓰지 않음 |

**[제안]** 정정 이력은 append-only `EvidenceLinkRevision {link_id, revision, actor(user|system|ai_candidate), action(accept|correct|reject|retract|supersede), prev_revision, reason_code, created_at}`로 둔다.
원문·AI 후보·검증 판정·사용자 판정은 서로 다른 레코드이며, 정정은 이전 revision을 삭제하지 않고 `supersede`한다.
근거 삭제·권한 철회는 해당 참조만 tombstone하고 다른 독립 근거와 과거 판정 이력은 보존한다(열람은 즉시 차단).

## Fixture 계획 (수락 기준 매핑)

**[제안]** 모두 합성 데이터로 작성하며 실제 사용자 문서·비공개 코드는 쓰지 않는다. 기대값은 축별 state로 기술한다.

| # | 시나리오 | 기대 축 상태 |
| --- | --- | --- |
| F1 | 구현은 있으나 해당 사용자 기여 근거 없음 | self_report=stated, observation=observed, attribution=unknown, support=insufficient |
| F2 | “N% 개선” 주장에 측정 자료 없음 | observation=observed(구현), support=unmeasured; 수치 명제는 Unverified |
| F3 | 공동 작업·대리 commit | attribution=partial; “단독 구현” 명제는 승인하지 않음 |
| F4 | 이메일/계정명만 일치 | attribution=unknown(귀속 방법 한계 기록) |
| F5 | 상충 측정(자기보고 수치 vs 업로드 artifact) | conflict=open; 두 값을 병기, 평균 금지 |
| F6 | manifest에만 라이브러리 존재 | observation=not_observed(직접 구현 명제); 의존성 선언은 별도 기록 |
| F7 | 근거 파일 삭제/rename | 해당 ref tombstone, 새 snapshot 재검증 전 support 재계산 대기, 이력 보존 |
| F8 | 사용자 정정 후 재정정 | revision 체인 `correct`→`supersede`; 원문·이전 판정 조회 가능 |
| F9 | 철회 중 job 진행 | generation fence로 게시 차단, 부분 산출물 정리 |
| F10 | 구버전 Assessment의 Verified | 과거 Attempt 보존, “현재 재검증 필요”를 별도 표시 |

## 검토 판정

**[추론]** 위 계약과 fixture는 #183 수락 기준(구현만·수치 없음·공동·상충·삭제·정정 이력)을 문서 수준에서 모두 대응한다.
**[미결정]** 저장 스키마 확정과 기여 identity 증거 범위는 #178/#185 및 승인된 구현 이슈에서 결정한다.
**NOT RUN**: fixture 실행·귀속 정확도·수치 재현은 구현 이슈 이전이므로 수행하지 않았다.

## 개발자 수준 무효화·캐시·작업 결합 (#185)

**[확인]** 2026-11-30 [jobs.rs](../../crates/adapters/src/jobs.rs)를 확인했다. 중복 제거는 `(kind, dedupe_key)` 유일성(queued/running/succeeded)이고 fence는 작업 단위다.
`NewJob.project_id`는 nullable이며 owner/generation 컬럼은 없다. 아래 계약은 구현이 없는 제안이다.

**[제안]** 사용자 단위 작업은 `project_id`가 없어도 인가를 생략하지 않는다. 작업 문맥에 `owner_user_id`·`profile_generation`·입력 revision을 두고 payload에는 ID만 넣는다.
`dedupe_key`는 `owner + 단계 + 입력 revision/hash + profile_generation + method/schema/prompt/model version`을 포함해 tenant·generation 간 충돌을 막는다(원문·코드·PII는 key에 넣지 않고 opaque hash만 사용).

## 단계별 의존성과 상태

| 산출물 | 의존하는 버전/입력 | stale 조건 | retired 조건 |
| --- | --- | --- | --- |
| ParsedDocument | document hash·parser/config | parser/config 변경 | 문서 삭제 |
| Claim/Experience 후보 | span hash·schema/prompt/model·동의 generation | 해당 버전 변경, 문서 교체 | 문서 삭제·동의 철회 |
| MatchRevision | experience revision·repo ID·scope | ID/scope/주장 정정 | 접근 상실 확인·삭제 |
| EvidenceLink | claim+match revision·snapshot·method | snapshot 변경, method 변경 | 근거/문서 삭제 |
| KnowledgeState | 근거·평가 참조·계산 버전 | 참조 stale, mapping 변경 | 사용자 삭제 |
| Assessment 결과 | assessment/concept version | 새 버전 발행(현재 재검증 필요) | 계정 삭제(**[확인]** 2026-11-30 #101 결정). 그 외에는 보존(삭제 대상 아님) |

**[제안]** `stale`은 재계산 대상이며 이전 결과는 “오래됨”으로 표시하고 읽을 수 있다. `retired`는 열람·추천에서 제외하고 정리 대상이다. 평가 이력은 계정 삭제를 제외하고 retired가 되지 않는다. **[확인]** 계정 삭제 시에는 평가 이력도 삭제한다(2026-11-30 #101 결정, [ADR-0001](decisions/0001-developer-knowledge-overlay.md)).

## 사건별 계약

| 사건 | 계약 — **[제안]** |
| --- | --- |
| 중복 이벤트 | 같은 dedupe_key는 no-op; 다른 generation이면 별도 작업 |
| 역순 이벤트 | 입력 revision/generation 비교로 오래된 이벤트의 게시 거부(최신만 게시) |
| 권한 회수 | 즉시 열람 차단 → generation 증가 → 진행 중 job 게시 거부 → 역참조로 stale/retired |
| 문서 교체 | 새 버전 파싱, 종속 후보·match·evidence stale; 사용자 확정 항목은 덮지 않고 차이 표시 |
| 모델/프롬프트/스키마 변경 | 해당 단계 이후만 stale; 이전 단계 결과 재사용 |
| 부분 실패 | 성공 단계만 게시, 실패 단계 표시·해당 단계만 재시도; 전체를 성공 처리하지 않음 |
| 모호한 과금(응답 불명 timeout) | usage unknown으로 기록, 예약을 성급히 환불하지 않음; 재시도는 같은 호출 식별자(fence 기반) 사용 |
| lease 만료 | fence 증가로 이전 holder의 게시 거부; 핸들러는 게시 전 fence·generation 확인 후 멱등 게시 |
| 삭제 복구(백업 복원) | tombstone을 복원 후 재적용, 복원된 데이터는 열람 전에 tombstone 대조; 삭제 후 재게시 불가 |

## 캐시 hit / 재분석 조건

**[제안]** hit: 같은 owner+같은 입력 hash+같은 모든 버전+현재 권한/generation 유효. 하나라도 다르면 해당 단계부터 재분석한다.
다른 사용자 사이의 캐시·응답은 hash 일치여도 공유하지 않는다. repo push는 문서 단계를 다시 실행하지 않고 영향 근거 단계만 stale로 한다.
캐시 key·payload·로그에는 코드/PII/원문을 넣지 않는다.

## fixture 계획

**[제안]** 합성 데이터만 쓴다.

| # | 시나리오 | 기대 |
| --- | --- | --- |
| I1 | 같은 입력 이벤트 두 번 | 작업 하나 |
| I2 | 두 사용자가 같은 문서 hash | 작업·캐시 분리 |
| I3 | 새 generation 이벤트 후 옛 이벤트 도착 | 옛 이벤트 게시 거부 |
| I4 | 철회 중 job 완료 | 게시 차단, 부분 산출물 정리 |
| I5 | 문서 교체 | 종속 항목 stale, 확정 판정 보존 |
| I6 | 모델 버전만 변경 | 추출 이후 단계만 재실행 |
| I7 | 한 단계 실패 | 성공분 게시, 실패분 재시도 |
| I8 | 응답 불명 timeout | usage unknown, 성급한 환불 없음 |
| I9 | lease 만료 후 이전 worker 게시 | fence 불일치로 거부 |
| I10 | 백업 복원 | tombstone 재적용, 열람 불가 |

## 검토 판정 (#185)

**[추론]** 위 의존성·사건표·fixture는 #185 수락 기준(중복·역순·권한회수·문서 교체·모델 변경·부분 실패·모호 과금·만료 lease·삭제 복구와 캐시 조건)을 문서 수준에서 대응한다.
**[미결정]** typed job context 스키마, 대규모 무효화 성능, 보관/백업 정리 순서는 구현 이슈와 #178/#101에서 정한다.
**NOT RUN**: 작업 큐·fence 동작 실험·fixture 실행은 수행하지 않았다.
