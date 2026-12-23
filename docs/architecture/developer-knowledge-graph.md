# Developer Knowledge Graph — 사용자 단위 관계 투영

> **[제안]** 기존 repository 단위 분석·학습 모델 위에 경험과 사용자 개념 상태를 연결하는 overlay를 둔다. 상태 **Proposed**.
> **[확인]** 2026-11-29 [도메인 정본](domain-model.md), 실제 identity/jobs/AI 코드와 [Epic #173](https://github.com/zaewc/unfolding/issues/173)을 대조했다.
> **[미결정]** 모델 승인은 #177/#184, 정책은 #178/#99/#101. 스키마·Graph DB·migration은 도입하지 않는다.
> **[제안]** 끝의 "Experience 표시 그룹 계약 (#211)"이 여러 repo 제품의 표시 그룹 계약이다. 멤버 단위(2026-12-01)와 계약·공개 범위(2026-12-10)는 소유자가 승인했고, 그룹 군집 노드 상한 수치는 **[미결정]**.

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
하나의 실제 제품을 여러 repo로 묶는 표현은 Experience가 아니라 별도 표시 그룹(소유자 판정 2026-11-30, 아래 #211 절)으로 표현하고 새 Repository 테이블을 중복 생성하지 않는다.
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

**[미결정]** #177/#184: concept mapping/평가 동등성 정책, 표시 그룹 가시량 상한(#211 절), typed Evidence 종류·권한 계약, projection 재계산 시점.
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

**[확인]** 2026-11-30 소유자 판정으로 독립 평가 이력(AssessmentAttempt)은 Profile 삭제 시에도 남긴다. 계정 삭제 시에는 평가 이력도 삭제한다(2026-11-30 #101 결정, [ADR-0001](decisions/0001-developer-knowledge-overlay.md)). #178 보관 정책에 반영해야 한다.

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
**[확인]** 2026-11-30 ADR-0001 소유자 판정 기록됨(Concept 동등성 정책은 보류). **[미결정]** 동등성 정책 최종안(2026-12-01 소유자: 계속 보류), 표시 그룹 가시량 상한(계약은 2026-12-10 승인), 상한 수치, 인덱스 효과는 승인·측정이 필요하다.
**NOT RUN**: `EXPLAIN`·부하·fixture 실행은 수행하지 않았다.

## Experience 표시 그룹 계약 (#211)

**[확인]** 2026-12-10 소유자가 계약을 승인했다(아래 검토 판정). 구현·스키마 승인이 아니다. **[확인]** 2026-11-30 [ADR-0001](decisions/0001-developer-knowledge-overlay.md) 소유자 판정이 "여러 repo 제품의 표시 그룹: 필요, 형태·소유·권한은 후속 설계"로 기록되어 있다.
그룹은 사용자가 여러 repo로 이루어진 제품을 한 묶음으로 보려는 **표시 전용** 개념이다. Project 경계·repo ID·성취·진척도·Verified는 바꾸거나 합치지 않는다.

### 엔티티 / ID / 소유 모듈

| 항목 | 제안 |
| --- | --- |
| 엔티티 | `ExperienceDisplayGroup`(이하 그룹)과 멤버 관계 `DisplayGroupMember` |
| ID | `group_id`(불투명·내부 생성, repo/Project 이름에서 파생하지 않음), `owner_user_id`, `revision`, `generation`, 사용자 입력 `label` |
| 멤버 | **[확인]** 2026-12-01 소유자 결정(대화 응답): 멤버 단위는 **Experience만**이며 Project를 직접 멤버로 두지 않는다. `member_ref`: Experience ID와 `added_at`, 표시 순서. 멤버 자체를 복제하지 않고 ID로만 참조 |
| 소유 모듈 | Knowledge Profile(위 소유 표 후보와 동일). Project·Snapshot·Assessment 모듈은 그룹을 알지 못한다 |
| 공개 범위 | 기본 비공개. 공개·공유는 이 계약 범위 밖이며 별도 동의(#99/#101) 이후 검토 |

### 관계

- 그룹 → Experience: 다대다. 한 Experience가 여러 그룹에 속할 수 있다.
- 그룹 → Project: **직접 연결하지 않는다.** Project는 Experience의 사용자 확인 MatchRevision을 통해서만 도달하며(P1과 동일), 그룹이 새 MatchRevision을 만들거나 확정하지 않는다.
- Project 직접 멤버는 없다(2026-12-01 결정). Project 의미(repo/branch 범위)와 repo ID는 변경하지 않는다.
- 그룹 안의 순서·라벨·접힘 상태는 표시 속성이며 어떤 도메인 판정에도 쓰지 않는다.

### 권한 lineage

1. 그룹은 접근 권한을 부여하지 않는다. 그룹 소유자임은 멤버 Project 열람 권한이 아니다.
2. 읽기 때마다 멤버별로 현재 권한과 generation(소유자 작업 generation, Project 접근 권한 generation)을 다시 확인한다. 캐시된 그룹 요약·합계를 권한 확인 없이 쓰지 않으며 캐시 키에 owner·권한 generation·계산 버전을 포함한다(위 권한 lineage 절과 동일).
3. 접근 불가 멤버는 **이름·repo 경로·개수를 모두 숨긴다.** 응답은 "멤버 N개 중 M개 접근 불가" 같은 구분도 노출하지 않고, 접근 가능한 멤버만 반환한다. 그룹 `label`은 사용자가 입력한 문자열이므로 자동으로 repo명을 채우지 않고, 생성 시 repo명 자동 제안은 접근 가능한 멤버에서만 한다.
4. 접근 불가 멤버의 존재를 암시하는 빈 슬롯·"숨김" 자리표시자·집계 점수 차이를 만들지 않는다.
5. 다른 사용자의 그룹·멤버·캐시와 공유하지 않는다(P3, G7과 동일).

### 삭제 / 폐기

| 사건 | 계약 |
| --- | --- |
| 그룹 삭제 | 그룹과 DisplayGroupMember 행만 삭제. Experience·MatchRevision·Project·Snapshot·EvidenceLink·AssessmentAttempt는 삭제하지 않음 |
| 멤버 Experience 삭제 | 해당 DisplayGroupMember를 역참조로 제거. 그룹과 다른 멤버는 유지 |
| 멤버 Project 연결 해제/삭제 | 해당 MatchRevision 차단(tombstone)에 따라 멤버 표시 제외. 그룹은 유지 |
| 멤버 권한 회수 | 삭제하지 않고 읽기에서만 제외(위 권한 lineage). 권한 복구 시 별도 작업 없이 다시 보임 |
| 마지막 멤버 제거 | 그룹은 빈 그룹으로 유지. 자동 삭제하지 않으며 사용자가 삭제 |
| 계정/Profile 삭제·동의 철회 | 기존 계약을 따른다: 그룹은 Profile 파생 데이터로 삭제, `generation` 증가로 진행 중 게시 차단. AssessmentAttempt는 Profile 삭제·동의 철회 시 ADR 판정대로 남기고, 계정 삭제 시에는 삭제(**[확인]** 2026-11-30 #101 결정, [ADR-0001](decisions/0001-developer-knowledge-overlay.md)) |
| 그룹 개명 | `label`만 새 revision으로 변경. ID·멤버·근거는 불변 |

### Atlas / Evidence Explorer / Timeline 처리

- **Atlas:** 그룹은 군집 라벨/경계로만 그린다. 노드 ID는 기존 Experience·Project ID를 유지하고 그룹 노드가 새 근거나 성취를 갖지 않는다. 그룹 군집 가시량은 기존 [가시량 예산](../design/developer-knowledge-atlas.md)에 포함하며 별도 상한은 두지 않고 수치는 측정 후 정한다(**[미결정]**). 접근 불가 멤버는 그리지 않는다.
- **Evidence Explorer:** 근거는 멤버 Experience/Project 단위로만 연다. 그룹 수준 근거·점수는 없으며 "그룹 Verified" 같은 표현을 쓰지 않는다. 그룹에서 진입해도 각 근거의 고정 SHA와 현재 권한 확인을 그대로 따른다.
- **Timeline:** 항목은 멤버 Experience별로 표시하고 그룹은 필터/묶음 보기일 뿐이다. 그룹 기간을 멤버 기간의 합집합으로 계산해 표시하지 않는다(불확실 기간 규칙 유지).
- 모든 화면에서 같은 concept의 평가는 멤버별 문맥(Project·모듈·버전·시점)으로 나란히 보여주고 합산·평균·최고값을 만들지 않는다(위 Concept 정책, G1·P6).
- 목록 동등 표면에서도 그룹 구성은 접근 가능한 멤버만 나열한다.

### 대안

| 대안 | 판단 — **[제안]** |
| --- | --- |
| 태그만(Experience의 자유 텍스트 태그) | 구현은 단순하나 이름 변경·중복 표기·소유/순서·빈 그룹·삭제 의미가 없고 태그 문자열이 repo명을 노출할 수 있다. 기각 후보 |
| Experience로 해결(한 Experience에 repo 여러 개) | ADR 소유자 판정으로 대체됨. 제품 단위 묶음과 개인 경험 단위가 다르다 |
| Project를 컨테이너화 | 안정 repo ID·CodeReference·권한·캐시 정체성이 깨져 기존 판단대로 기각 |
| 그룹 수준 진척도/Verified 집계 | 소유자 판정(자동 이관·합산 금지)에 위배. 기각 |
| 그룹이 멤버 접근을 상속 | 권한 확대 위험. 기각 |

### 합성 fixture 계획

**[제안]** 실제 문서·비공개 코드는 쓰지 않는다. 기존 P1–P6, G1–G8과 겹치지 않는다.

| # | 시나리오 | 기대 |
| --- | --- | --- |
| D1 | 멤버 repo 하나의 권한 회수 | 그 멤버만 즉시 제외, 이름·개수 단서 없음, 나머지 유지 |
| D2 | 멤버 Experience 삭제 | 멤버 관계 제거, 그룹·다른 멤버·Attempt 보존 |
| D3 | 같은 repo(Project)를 가진 Experience들이 서로 다른 두 그룹에 속함 | 각 그룹에 표시, Project·평가 단일, 합산 중복 없음 |
| D4 | 빈 그룹 | 유지, 빈 상태 표시, 자동 삭제 없음 |
| D5 | 그룹 개명 | ID·멤버·근거 불변, 이전 label 노출 없음 |
| D6 | 그룹 삭제 | 그룹/멤버 관계만 삭제, Experience·Project·평가 이력 보존 |
| D7 | 멤버가 서로 다른 평가를 가진 같은 concept | 합산 없음, 멤버별 문맥 표시 |
| D8 | 다른 사용자가 같은 repo로 그룹 구성 | 그룹·캐시 완전 분리 |
| D9 | 접근 불가 멤버만 남은 그룹 | 접근 가능 멤버 없는 빈 그룹처럼 보이고 repo명·개수 비노출 |
| D10 | 권한 복구 | 별도 작업 없이 멤버 재표시, 이전 캐시 합계 재사용 없음 |

### 검토 판정 (#211)

**[추론]** 위 계약은 #211 수락 기준(계약·대안·합성 fixture·판정 기록)을 문서 수준에서 대응한다.
**[확인]** 2026-12-10 소유자 판정(대화 전달): 표시 전용 그룹(점수·진척도·권한 합산 없음)을 승인했다. 공개 범위는 비공개만이며 공유는 후속이다. 가시량 상한은 기존 Atlas 예산에 포함하고 수치는 측정 후 정한다. 멤버 단위는 2026-12-01 결정을 유지한다.
**[미결정]** 가시량 상한 수치. 구현은 별도 승인된 이슈에서만 한다.
**NOT RUN**: fixture·권한·삭제 연쇄·렌더 검증은 수행하지 않았다.
