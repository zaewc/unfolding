# Developer Knowledge Graph — 사용자 단위 관계 투영

> **[제안]** 기존 repository 단위 분석·학습 모델 위에 경험과 사용자 개념 상태를 연결하는 overlay를 둔다. 상태 **Proposed**.
> **[확인]** 2026-11-29 [도메인 정본](domain-model.md), 실제 identity/jobs/AI 코드와 [Epic #173](https://github.com/zaewc/unfolding/issues/173)을 대조했다.
> **[미결정]** 모델 승인은 #177/#184, 정책은 #178/#99/#101. 스키마·Graph DB·migration은 도입하지 않는다.

## 배경 / 문제 / 목표 / 비목표

**[제안]** 경험은 여러 저장소와 연결되지만 현재 Project는 안정 repo ID·선택 branch·generation을 가진 분석 경계다.
사용자 지식을 추가하면서 Project를 여러 repo의 컨테이너로 바꾸면 CodeReference·권한·캐시 정체성이 깨질 수 있다.
목표는 기존 경계를 보존하는 사용자별 관계·provenance·평가 조회다. 그래프 DB, 전역 사용자 비교, 팀 기여 판정, 성취 자동 병합은 비목표다.

## 기능 요구사항 / 엔티티 재사용

**[제안]** 아래 이름은 신규 설계 후보다. 기존 이름의 정의는 domain-model.md가 정본이며 승인 전 DB 모델로 간주하지 않는다.

| 요청 엔티티 | 재사용/확장 방안 | 최소 식별자·필드 |
| --- | --- | --- |
| Developer | 별도 인증 엔티티 없이 User의 학습 관점 | user_id; GitHub login/email을 안정 키로 쓰지 않음 |
| Profile | 신규 DeveloperKnowledgeProfile, Identity와 분리 | user_id·goals·consent_revision·generation; 기본 비공개 |
| Document | 신규 Document + 불변 DocumentVersion | owner_user_id·document_id·version_id·content_hash·media_type·parser_version·상태 |
| Experience | 사용자 소유 신규 경험 + revision | owner·experience_id·기간(unknown 허용)·역할·source spans·검토 revision |
| Claim | 경험의 개별 자기보고 주장 | claim_id·revision·내용/종류·document spans·user correction·accepted/rejected |
| Project / Repository | 기존 Project와 안정 provider repo ID 재사용 | 경험↔Project 연결은 별도 MatchRevision; Project 의미 변경 없음 |
| Contribution | 독립 사람 모델 대신 Evidence의 기여 귀속 축 | provider actor ID·commit/PR ID·당시 identity 연결·방법·한계 |
| Feature / Technology | 기존 FeatureRevision·ProjectTechnology | project·snapshot·entity ID; 여러 프로젝트의 관찰값을 복제하지 않음 |
| Concept | #48의 카탈로그 안정 concept ID 확장 후보 | concept_id·catalog_version·선수 관계; 이름 문자열만으로 병합 금지 |
| CodeReference | 기존 불변 참조 재사용 | project·snapshot·commit/blob SHA·path·범위 |
| Evidence | 신규 EvidenceLink: Claim과 원문/코드/측정/기여 artifact 연결 | link_id·owner·claim_revision·typed refs·검증 축·방법/버전·상충 이유 |
| Assessment / LearningModule | 기존 버전/시도와 프로젝트 내 공통 모듈 유지 | assessment/attempt/lesson version·module_id·concept mapping version |
| KnowledgeState | user+concept의 파생 read model, 성취 원본 아님 | 경험/코드/학습/진단/평가/추천 참조·계산 버전·freshness |

## 제안 관계와 스키마 경계

**[제안]** `User → Experience`, `DocumentVersion → Claim → Experience`, `Experience ↔ Project`는 소유·출처·확인 관계다.
`FeatureRevision → CodeReference`, `Claim → EvidenceLink → typed reference`, `ProjectTechnology → Concept`,
`Concept → prerequisite Concept`, `User → AssessmentAttempt → Concept`를 연결한다. 관계는 종류·owner·근거 revision을 갖는다.
하나의 실제 제품을 여러 repo로 묶는 표현은 Experience/선택적 표시 그룹으로 해결하고 새 Repository 테이블을 중복 생성하지 않는다.
monorepo subpath는 MatchRevision의 범위이며 자동으로 별도 Project/평가 정체성을 만들지 않는다.
문서 span은 DocumentVersion+page+문자 범위/선택적 bbox, CodeReference는 각자의 snapshot에 고정한다.
한 EvidenceLink가 여러 저장소를 참조할 수 있지만 각 참조의 SHA·권한을 따로 검증하며 하나의 snapshot처럼 합치지 않는다.

## 비기능 요구사항 / 정체성과 격리

**[제안]** 사용자별 관계·현재 권한을 적용한 bounded traversal, 불변 원본과 재계산 가능한 투영, 역참조 삭제를 요구한다.
같은 개념의 여러 프로젝트 사용은 concept ID로 연결하되 LearningProgress(user+module)는 그대로 유지한다.
다른 module/assessment의 Verified를 자동 복사하지 않는다. 개인 지식 상태는 평가 시점·context·문항/정책 버전과 출처를 보여준다.
개념 동등성이나 선행 관계를 AI 이름 유사성으로 확정하지 않고 검토 가능한 catalog mapping으로 관리한다.
graph 크기·경험 연차·클릭·기술 빈도는 숙련도 점수가 아니다. 자기보고 삭제로 다른 독립 평가 기록을 거짓으로 지우지 않는다.

## 처리 책임과 작업 소유권

**[제안]** Identity는 User/세션, Knowledge Profile 모듈 후보는 문서/경험/검토, Integrations/Projects는 접근·repo 매칭 권한,
Analysis는 snapshot/코드, Learning/Assessment는 기존 콘텐츠/시도, projection query는 권한 있는 참조 조합을 소유한다.
같은 바이너리·PostgreSQL 안의 논리 모듈부터 시작하며 새 crate/서비스를 미리 만들지 않는다.
**[확인]** 2026-11-29 [NewJob](../../crates/adapters/src/jobs.rs)은 nullable project_id·임의 JSON payload를 받고 현재 사용자 소유 필드는 없다.
**[제안]** 문서 작업을 project_id=None으로 넣는 것만으로 인가가 완성되지 않는다. 후속 구현은 owner_user_id·profile generation·
document revision을 검증하는 typed job context와 원자적 등록/게시 계약을 먼저 정한다. payload에는 원문을 넣지 않는다.
현재 [main worker](../../crates/app/src/main.rs)의 빈 Registry를 연결하는 작업도 별도 구현이며 이미 있는 것으로 전제하지 않는다.

## 저장과 조회 / 대안 / trade-off

**[제안]** PostgreSQL 관계 테이블·typed foreign keys·owner/revision별 인덱스를 우선한다. document/claim/match/entity 역참조로 무효화·삭제한다.
그래프 모양의 화면이 별도 Graph DB를 요구하지 않는다. 1-hop 조회·종류 필터·cursor·가시량 제한을 API 계약에서 정한다.
필요한 경우 제한된 깊이의 재귀 query를 검토하되 노드/관계 상한·권한 조건·query plan을 측정한다.
범용 EAV edge 테이블은 유연하지만 타입/권한 제약이 약해질 수 있어 핵심 관계의 기본 저장소로 채택하지 않는다.
Graph DB 대안은 깊은 탐색에 유리할 수 있으나 동기화·삭제·운영 부담을 늘린다. Postgres 병목 증거 전 도입하지 않는다.
Project를 다중 repo로 재정의하는 대안은 현 불변 조건과 충돌하므로 [ADR-0001](decisions/0001-developer-knowledge-overlay.md)에서 제외 제안한다.

## 의존성 / 위험 / 수락 기준

**[제안]** #177/#178 → 경험/매칭/근거 #179–#183 → #184 → 증분 #185·Atlas #186, 진단 #188 순이다. 기존 #48/#50/#57도 필요하다.
주요 위험은 거짓 기여 귀속, concept 오병합, 사용자 간 캐시 혼합, 한 근거 철회로 영향 전체를 찾지 못하는 것이다.
수락은 다대다·fork/monorepo·공동 작업·중복 concept·과거 Verified·권한 회수·문서 삭제의 합성 fixture와 권한별 query plan으로 확인한다.
문서만으로 쿼리 성능·데이터 무결성·운영 삭제가 검증된 것으로 보고하지 않는다.

## 미결정 질문

**[미결정]** #177/#184: concept mapping/평가 동등성 정책, 표시 그룹 필요성, typed Evidence 종류·권한 계약, projection 재계산 시점.
#185: 사용자 작업 소유권·generation·원자적 publish·역참조 무효화와 보관 정리 구현 순서. #178: 원문 삭제와 독립 평가 이력의 보관 경계.

## 소유 모듈 / ID / 관계·삭제 계약 (#177)

**[제안]** 논리 모듈 소유 후보와 식별자 규칙이다. 테이블 이름·컬럼은 구현 이슈에서 정한다.

| 엔티티 | 소유 모듈(후보) | 식별자 / 불변 규칙 |
| --- | --- | --- |
| User | Identity (기존) | `user_id`; Profile은 이를 참조만 하고 인증 정보를 복제하지 않음 |
| DeveloperKnowledgeProfile | Knowledge Profile | `user_id`당 최대 1개; 기본 비공개; `consent_revision`·`generation` 보유 |
| Document / DocumentVersion | Knowledge Profile | 버전은 불변(`content_hash`); 교체는 새 버전, 이전 버전은 삭제 전까지 계보 유지 |
| Experience / Claim | Knowledge Profile | owner 고정; 정정은 revision 추가이며 원문 span은 수정하지 않음 |
| MatchRevision | Knowledge Profile | Experience↔Project(+선택 subpath) 사용자 확인 기록; 사용자 확인 없이 확정하지 않음 |
| EvidenceLink | Knowledge Profile | [evidence-mapping.md](evidence-mapping.md) 계약; 참조는 각자의 SHA·권한 유지 |
| KnowledgeState | projection (파생) | user+concept 읽기 모델; 원장 아님, 언제든 재계산·폐기 가능 |
| Project / Snapshot / CodeReference / Assessment | 기존 모듈 | 의미·ID 변경 없음; Profile은 ID로만 참조 |

## 관계·삭제 계약

**[제안]** 모든 Profile 엔티티는 `owner_user_id`로 격리하고 조회·작업은 현재 권한을 다시 확인한다.

| 사건 | 계약 |
| --- | --- |
| Document 삭제 | 해당 DocumentVersion·span·파생 Claim 후보 삭제; 사용자가 확정한 Claim/Experience는 원문 참조만 tombstone하고 사용자 선택에 따라 유지/삭제 |
| Experience 삭제 | MatchRevision·EvidenceLink·KnowledgeState 기여분 연쇄 삭제/재계산; AssessmentAttempt는 삭제하지 않음 |
| Project 연결 해제 | 해당 MatchRevision·EvidenceLink 참조 차단(tombstone); Project 삭제 상태기계를 따름 |
| 계정/Profile 삭제 | 접근 차단 → 작업 취소 → 파생물·캐시 정리; 감사용 최소 메타데이터만 원문 없이 분리 가능(기한은 #101) |
| 동의 철회 | 열람·추천·게시 즉시 차단, `generation` 증가로 진행 중 job 게시 방지 |

**[확인]** 2026-11-30 소유자 판정으로 독립 평가 이력(AssessmentAttempt)은 Profile 삭제 시에도 남긴다([ADR-0001](decisions/0001-developer-knowledge-overlay.md)). #178 보관 정책에 반영해야 한다.

## 합성 fixture 계획

**[제안]** 실제 사용자 문서·비공개 코드는 쓰지 않는다.

| # | 시나리오 | 기대 |
| --- | --- | --- |
| P1 | 한 Experience가 repo 2개와 연결 | MatchRevision 2개; Project는 각자 유지 |
| P2 | monorepo 일부만 해당 | subpath는 MatchRevision 범위; 새 Project 미생성 |
| P3 | 두 사용자가 같은 repo 매칭 | 서로의 Experience·캐시·응답 비공유 |
| P4 | 문서 삭제 | 원문·후보 삭제, 확정 Claim은 tombstone 참조, 평가 이력 보존 |
| P5 | 동의 철회 중 job 진행 | generation 불일치로 게시 차단 |
| P6 | 같은 concept의 서로 다른 평가 | 자동 병합 없음; 각 평가 문맥 표시 |

## 대안 검토와 소유자 판정 상태

**[제안]** 대안(Project 다중 repo화·사용자별 코드/평가 복제·Graph DB 선행·EAV 범용 edge)은 위 ADR 표와 본 문서 저장 절의 판단을 유지하며 이번 검토에서 새 대안을 채택하지 않았다.
**[추론]** 위 계약은 #177 수락 기준(소유 모듈·ID·관계/삭제 계약·대안·ADR 검토)을 문서 수준에서 충족한다.
**[확인]** 2026-11-30 [ADR-0001](decisions/0001-developer-knowledge-overlay.md)에 소유자 판정이 기록되었다(핵심 결정 승인, 표시 그룹 필요, Attempt 보존).
**NOT RUN**: fixture 실행·권한별 query plan·삭제 연쇄 검증은 구현 이슈 이전이므로 수행하지 않았다.

## 관계 투영·인덱스·bounded traversal 계획 (#184)

**[제안]** 관계는 typed 테이블(논리 이름)로 두고 모든 조회는 `owner_user_id`를 첫 조건으로 받는다. 이름·컬럼은 구현 이슈에서 확정한다.

| 관계(논리) | 조회 방향 | 인덱스 후보 |
| --- | --- | --- |
| Experience → MatchRevision → Project | 경험에서 프로젝트, 프로젝트에서 경험(역참조) | `(owner, experience_id)`, `(owner, project_id)` |
| Claim → EvidenceLink → typed ref | claim별 근거, 근거 참조에서 역추적 | `(owner, claim_id)`, `(ref_kind, ref_id)` |
| Project → ProjectTechnology → Concept | 개념별 사용 프로젝트 | `(concept_id, project_id)` |
| Concept → prerequisite Concept | 선수 관계 한 단계 | `(concept_id)`, 역방향 `(prereq_concept_id)` |
| User → AssessmentAttempt → Concept | 개념별 시도 이력 | `(owner, concept_id, created_at)` |
| KnowledgeState | user+concept | `(owner, concept_id)` 유일 |

**[제안]** 역참조 인덱스는 삭제·무효화(#185)가 대상 ID에서 종속 관계를 찾는 데 쓴다. 인덱스 효과와 쓰기 비용은 측정 전 가정이다.

## Bounded traversal 계약

**[제안]** 기본은 1-hop 조회이며 호출마다 상한을 적용한다.

| 제한 | 계약 |
| --- | --- |
| 깊이 | 기본 1, 최대 2(선수 개념 확장만); 재귀 CTE는 깊이·노드 수 상한 없이 쓰지 않음 |
| 노드/관계 수 | 응답당 상한 + cursor; 초과분은 “더 보기”로 제공, 잘림을 명시 |
| 종류 필터 | 관계 종류를 필수 지정(전체 종류 한 번에 탐색 금지) |
| 권한 | 각 Project 참조는 조회 시점의 현재 권한과 generation으로 필터; 접근 불가 노드는 존재를 드러내지 않음 |
| 시간 | 질의 timeout; 초과 시 부분 결과가 아닌 명시적 실패/재시도 |

**[미결정]** 구체 상한 수치와 query plan은 합성 데이터로 `EXPLAIN`을 실행해 정한다. 이번 작업에서는 실행하지 않았다(NOT RUN).

## Concept 동등성과 진척도 정책

**[제안]** Concept는 카탈로그의 안정 `concept_id`와 `catalog_version`으로 식별한다. 이름 문자열·AI 유사도로 병합하지 않는다.
동등성/상위·하위 관계는 검토 가능한 mapping 레코드(`mapping_version`, 근거, 검토자)로만 만들고, mapping이 바뀌면 파생 KnowledgeState를 stale로 표시해 재계산한다.
서로 다른 프로젝트의 모듈 성취는 자동 병합하지 않는다. 같은 concept의 Verified는 각 Assessment의 모듈·버전·시점·문항 정책과 함께 나란히 보여준다.
KnowledgeState는 위 근거 참조와 계산 버전을 가진 파생 read model이며 삭제·재계산 가능하다. 성취의 원본은 AssessmentAttempt다.

## 권한 lineage

**[제안]** KnowledgeState·투영 결과는 기여한 Project 참조를 보존하고, 조회 시 현재 권한을 다시 확인해 접근 불가 Project의 기여분을 제외한다(캐시된 총합을 그대로 보여주지 않는다).
다른 사용자의 분석 결과·캐시를 참조하지 않으며 캐시 키에 owner·권한 generation·계산 버전을 포함한다.

## 추가 fixture 계획

**[제안]** 합성 데이터만 쓴다. 기존 P1–P6과 겹치지 않는 항목이다.

| # | 시나리오 | 기대 |
| --- | --- | --- |
| G1 | 같은 concept를 두 프로젝트가 사용 | concept로 연결, 성취 자동 병합 없음 |
| G2 | 이름은 같고 concept_id가 다름 | 병합하지 않음, mapping 검토 대기 |
| G3 | mapping 변경 | 파생 KnowledgeState stale→재계산, 원 Attempt 보존 |
| G4 | 한 프로젝트 권한 회수 | 그 프로젝트 기여분 즉시 제외, 다른 근거 유지 |
| G5 | Experience/Document 삭제 | 역참조로 종속 관계 정리, Attempt 보존 |
| G6 | 깊이/노드 상한 초과 요청 | 잘림 명시·cursor 제공, 무제한 확장 없음 |
| G7 | 다른 사용자가 같은 repo 사용 | 투영·캐시 완전 분리 |
| G8 | 구버전 Verified | 과거 버전으로 표시, 현재 재검증 필요 별도 계산 |

## ADR 판정 상태 (#184)

**[추론]** 위 계획은 #184 수락 기준(관계/역참조 인덱스·bounded traversal·중복 개념·권한철회·삭제 전파·진척도 fixture)을 문서 수준에서 대응한다.
**[확인]** 2026-11-30 ADR-0001 소유자 판정 기록됨(Concept 동등성 정책은 보류). **[미결정]** 동등성 정책 최종안, 표시 그룹 계약, 상한 수치, 인덱스 효과는 승인·측정이 필요하다.
**NOT RUN**: `EXPLAIN`·부하·fixture 실행은 수행하지 않았다.
