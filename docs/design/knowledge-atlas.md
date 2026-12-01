# Knowledge Atlas — 프로젝트의 지식 지도

> **[확인]** 2026-11-29 [#170](https://github.com/zaewc/unfolding/issues/170)의 Spatial / Explorative 방향을 따른다.
> **[제안]** Project Overview의 관계·점진 공개·프런트엔드 경계를 정의한다. 전체 그래프는 기본 노출하지 않는다.
> **[확인]** #240 owner comment, 2026-12-01: 노드 표시는 “모듈”, 조회·렌더 잠정 상한은 기본 40/80, 명시적 확장 후 200/400이다.
> 기준: [공간 디자인 시스템](spatial-design-system.md), [도메인 모델](../architecture/domain-model.md). API·DB 스키마를 새로 확정하지 않는다.

## 탐색과 관계

**[제안]** 첫 진입은 프로젝트명·branch·게시 snapshot SHA·분석 범위와 기능 군집을 보여준다.
기능 선택 시 직접 연결된 기술·모듈만 펼치고, 코드는 근거 요약에서 추가로 연다.
재방문은 저장한 초점·뷰포트로 돌아간다. 미분석은 분석 시작, partial은 누락 범위와 가능한 탐색을 제공한다.

| 표현 | 도메인 근거 / 의미 — **[제안]** |
| --- | --- |
| 기능 → 기술 “사용” | FeatureRevision·ProjectTechnology·FeatureTechnology의 사용 근거; manifest 발견만 있으면 “설치됨, 사용 미확인” |
| 기능/기술 → 모듈 “학습” | LearningPath·PathModule이 공유 LearningModule을 참조; 두 경로에서 진척도 중복 생성 금지 |
| 모듈 → 모듈 “선수” | LearningModule의 선수 관계; 별도 개념 정체성으로 표시하지 않음 |
| 기능/모듈 → 코드 “근거” | 같은 AnalysisSnapshot의 CodeReference; path·심볼·blob SHA·줄 범위를 검사 패널로 연결 |

**[확인]** [#240 owner comment, 2026-12-01](https://github.com/zaewc/unfolding/issues/240): D5 노드 표시는 “개념” 대신 “모듈”로 한다. [ADR-0001](../architecture/decisions/0001-developer-knowledge-overlay.md)에서 프로젝트별 모듈 성취를 자동 통합하지 않으며 개념 동등성 정책은 보류 상태이므로, 프로젝트 간 이해로 읽힐 표현을 피한다.

**[제안]** 선은 관계명과 방향을 갖는다. 단순 관련성에는 실행 순서를 뜻하는 화살표를 쓰지 않는다.
검증 근거와 AI 추론은 실선/점선 및 “근거 확인/추론” 문구로 함께 구분한다. 근거 없는 관계는 사실로 게시하지 않는다.
교차선은 선택한 대상의 이웃을 강조해 줄이고, 숨겨진 관계 수와 “연결 더 보기”를 제공한다.
Context Panel에는 유형·설명·관계 이유·출처·최신 여부·다음 학습·정정 행동을 둔다.

## 데이터·배치·상호작용 경계

| 계층 | 책임 — **[제안]** |
| --- | --- |
| Domain entities | 권한 있는 snapshot·안정 entity ID·revision·근거·버전별 진척도; 서버 계약이 원본 |
| Graph projection | 도메인 ID를 참조하는 유형화 node/edge와 관계 이유; React Flow 타입에 도메인을 종속시키지 않음 |
| Graph layout | node ID→좌표·크기·군집·layout version; 결정적인 프런트엔드 배치 함수 |
| Interaction state | 선택·확장 집합·검색·필터·초점 이력·viewport; 도메인이나 학습 성취를 변경하지 않음 |
| Renderer adapter | projection/layout을 React Flow props로 변환; inspector와 목록은 표준 React |

**[제안]** 군집·유형 순서와 안정 ID 정렬, 고정 간격의 슬롯 배치를 초기 알고리즘으로 한다.
좌표 캐시는 사용자·project·branch·layout version별로 격리하고 snapshot별 유효 ID를 대조한다.
재접속 시 기존 좌표를 복원하고 증분 분석은 새 노드만 인접한 빈 슬롯에 넣는다. 선택·검색·필터는 재배치를 유발하지 않는다.
삭제된 대상은 이력에 “현재 버전에 없음”을 표시한다. split/merge는 도메인 계보를 따르고 성취·위치를 무작정 복제하지 않는다.
명시적 “배치 초기화”만 전체 재배치를 허용하며 이전 뷰 복구를 제공한다. 캐시 유실 시 같은 입력은 같은 기본 좌표를 만든다.
저장에는 코드 발췌를 넣지 않으며 권한 회수/삭제 시 접근 차단·로컬 상태 정리를 수행한다. 기기 간 동기화는 별도 계약 전 제외한다.

## 라이브러리 평가와 성능

**[확인]** 2026-11-29 공식 문서에서 React Flow의 [키보드·ARIA 지원](https://reactflow.dev/learn/advanced-use/accessibility),
[저장·복원 예제](https://reactflow.dev/examples/interaction/save-and-restore),
[큰 그래프 최적화](https://reactflow.dev/learn/advanced-use/performance)를 확인했다. [현재 의존성](../../apps/web/package.json)에는 React Flow가 없다.
**[제안]** 프로토타입의 지도 렌더러로 React Flow를 우선 평가·사용한다. 직접 SVG 구현보다 탐색 기반을 재사용할 수 있지만,
결정적 배치·증분 안정성·제품 접근성은 별도로 구현/검증한다. 정적 설명은 React/SVG로 충분하며 전체 화면의 기반으로 강제하지 않는다.
설치 이슈에서 정확한 버전·React 호환성·라이선스·유지보수·번들 증가를 검증하고 의존성을 정당화한다.

**[확인]** #240 owner comment, 2026-12-01: #216의 조회·렌더 단위 상한을 기본 40노드/80엣지, 명시적 확장 후 200노드/400엣지, 가시 노드 60개 초과부터 군집으로 잠정 확정했다. 총 노드 수에는 상한을 두지 않는다. 실제 이웃 API 지연을 측정한 뒤 재검토한다.
**[제안]** 초기 가시 범위는 1-hop으로 제한한다.
확장은 페이지 단위이며 전체 데이터를 받아 숨기는 방식은 피한다. 이웃 조회 계약은 후속 API 이슈에서 정의한다.
총량과 가시량을 분리하고 캐시·구독은 선택 ID 단위로 유지한다. 노드 컴포넌트/콜백 안정화, 복잡한 그림자·상시 선 애니메이션 배제를 검토한다.
프로토타입에서 총 1,000/10,000노드 fixture, 가시 40/200노드로 pan/선택/확장 시간·메모리·요청량을 기록한다.
확장 취소·오래된 응답 무시·부분 오류 재시도를 지원하고 느리면 가시 범위를 줄여 목록 탐색을 유지한다.
**[확인]** #240 owner comment, 2026-12-01: 가시 200개 compact 레이아웃은 지금 만들지 않는다. 사용자 과제로 60개 초과 군집의 충분성을 확인한 뒤 재검토한다.
**[미결정]** 실제 API 기준 성능 예산·추가 배치 라이브러리는 측정 후 정한다. 현재 성능 보장은 없다.

## AI의 경계

**[제안]** AI는 허용된 entity ID 사이의 의미·관계 후보와 근거를 반환한다. 서버가 참조·유형·권한·snapshot을 검증한다.
좌표·애니메이션·실행 코드는 프런트엔드가 통제한다. AI가 임의 JSX/JavaScript/CSS/HTML을 생성해 실행하도록 허용하지 않는다.
향후 Generative UI는 버전 있는 component registry와 props schema로 검증한 선언만 허용한다.
예: 코드 범위·흐름 단계·비교 설명 컴포넌트; 미등록 유형/prop은 거부하고 일반 설명으로 대체한다. `eval`·임의 import·HTML 삽입은 금지한다.
