# ADR-0001 — Developer Knowledge를 기존 모델의 overlay로 확장

> **[확인]** 상태: **Accepted(핵심 결정 한정)**, 2026-11-30 소유자 판정. 작성일 2026-11-29. [결정 #177](https://github.com/zaewc/unfolding/issues/177)·[설계 #184](https://github.com/zaewc/unfolding/issues/184)에서 검토한다.
> 배경: 기존 Project·snapshot·평가 정체성을 보존하면서 사용자 경험과 개념을 연결한다.
> Accepted는 아래 "소유자 판정"의 항목에만 적용되며 구현 승인이 아니다. 구현은 별도 이슈로 분리한다.

## 배경과 문제

**[확인]** 2026-11-29 [기존 도메인 정본](../domain-model.md)은 Project를 repo/branch 범위, LearningModule을 프로젝트 내 개념,
LearningProgress를 user+module로 정의한다. 이는 기존 설계 계약이며 모든 엔티티의 DB 구현을 뜻하지 않는다.
**[제안]** 개인 경험을 표현하려고 Project를 다중 repo로 바꾸거나 사용자별 평행 코드 모델을 만들면 권한·참조·성취가 갈라질 수 있다.

## 목표 / 비목표 / 요구사항

**[제안]** 목표는 경험 다대다 연결·출처 고정·사용자 개념 조회다. 인증 Developer·Repository·Assessment를 중복 생성하거나 Graph DB를 선행 도입하지 않는다.
기능 요구는 Document/Experience/Claim/EvidenceLink와 기존 ID의 연결, 비기능 요구는 tenant 격리·불변 근거·삭제 lineage·bounded query다.

## 제안 결정

**[제안]** Developer는 User의 관점이고 지식 프로필은 별도 논리 책임이다. Project는 기존 경계를 유지한다.
Experience↔Project의 사용자 확인 MatchRevision으로 여러 repo/monorepo 범위를 표현한다.
KnowledgeState(user+concept)는 평가·경험·코드 관찰을 참조하는 read model이며 기존 진척도의 대체 원장이 아니다.
PostgreSQL의 typed 관계와 권한 있는 투영부터 검토한다. AI는 의미 관계 후보를 제시하고 deterministic frontend가 공간 배치를 통제한다.
동일 개념의 프로젝트별 Verified 자동 이관·합산은 금지 제안하며 동등성 정책이 필요하면 별도 검토한다.

## 대안과 trade-off

| 대안 | 장점 | 비용/판단 — **[제안]** |
| --- | --- | --- |
| 사용자 overlay | 기존 코드/평가 재사용, provenance 경계 유지 | cross-project join·역참조 삭제·개념 mapping 복잡도; 우선 제안 |
| Project를 다중 repo 제품으로 변경 | 실제 제품 묶음 표현이 직관적 | 기존 repo/branch·snapshot·권한 계약 파급; 현재 제안에서 제외 |
| 사용자별 코드/평가 복제 | 단일 사용자 조회 간단 | 중복 분석·캐시·권한·stale·성취 불일치; 제외 |
| Graph DB 선행 | 깊은 graph traversal 모델링 | 이중 저장/운영·삭제·동기화 비용; Postgres 성능 증거 전 보류 |

## 의존성 / 위험 / 수락 기준

**[제안]** #177 모델 결정·#178 정책·#48 개념·#57 평가·#184 투영 설계가 필요하다.
위험은 concept 오병합·공동 기여 오인·권한별 graph 누출·삭제 후 파생물 잔존이다.
수락은 다대다 경험/monorepo·동일 concept의 다른 평가·권한 회수·문서 삭제 fixture, query plan/가시량 실험과 소유자 판정 기록이다.
Accepted 전 승인자·날짜·판정 근거를 기록하고 불변 조건 변경을 기존 정본과 함께 검토한다.

## 미결정 / 후속

**[미결정]** #177/#184: Concept ID/mapping version, 평가 동등성 정책, 사용자 작업 인가 context·DB 관계의 정확한 이름.
#178: 삭제 시 독립 평가 이력과 소스 파생물의 보관 경계. 세부 설계는 [확장 모델](../developer-knowledge-graph.md)에 둔다.

## 소유자 판정 (2026-11-30)

**[확인]** 판정자: 소유자(zaewc). 일자: 2026-11-30. 근거: 본 ADR의 대안 표와 [확장 모델](../developer-knowledge-graph.md) 검토. 판정은 소유자의 대화 응답으로 받았다.

| 항목 | 판정 |
| --- | --- |
| 핵심 결정(User 관점 Developer·별도 지식 프로필·Project 유지·MatchRevision 연결·PostgreSQL typed 관계) | **승인** |
| 동일 concept의 프로젝트별 Verified 자동 이관·합산 금지 | **승인** |
| Concept 동등성 mapping 정책(검토자·절차) | **보류 [미결정]** — 보류 중에는 이름·AI 유사도로 병합하지 않는 현재 제안을 유지 |
| Profile/문서 삭제 시 AssessmentAttempt | **남김** — 독립 평가 이력은 삭제하지 않음(#178 반영 필요) |
| 여러 repo 제품의 표시 그룹 | **필요** — 별도 그룹 개념을 둔다. 형태·소유·권한 계약은 후속 설계 필요 |
| 계정 삭제 시 평가 이력 | **삭제** — 2026-11-30 #101 결정(프로필·문서 삭제 시에만 유지) |
| 구현 승인 | **미승인** — 별도 승인된 이슈에서만 |

**[확인]** 표시 그룹 승인으로 위 "표시 그룹은 Experience로 해결" 제안은 대체된다. 그룹은 Project 경계와 repo ID를 바꾸지 않는 사용자 소유 표시 개념이어야 한다.
