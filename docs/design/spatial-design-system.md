# Spatial Design System — Unfolding Interface

> **[확인]** 2026-11-29 소유자의 [방향 고정 요청 #170](https://github.com/zaewc/unfolding/issues/170): **B. Spatial / Explorative**가 승인 방향이다.
> 핵심 경험명은 **Unfolding Interface**. 소프트웨어 지식을 공간적·연결적·점진적으로 탐색한다.
> **[확인]** 2026-12-16 소유자가 구조·프로토타입 검토 게이트를 폐지했다. UI는 화면별 이슈로 프로덕션 화면에 직접 구현하고 반복 개선한다. 실제 데이터 게이트 #99/#101은 유지한다.
> **[제안]** 아래는 설계 구조이며 구현 완료가 아니다.
> **[확인]** #240 owner comment, 2026-12-01: **구조·접근성 검증 통과, 학습 효과 미검증**. 사용자 과제와 실기기 검증은 남아 있다.
> **[확인]** 2026-12-09 소유자가 게이트 2를 승인했다([#240 코멘트](https://github.com/zaewc/unfolding/issues/240#issuecomment-7541537919)). NOT RUN 항목은 그대로 남는다.

## 결정과 시각 계약

**[확인]** 이번 결정은 #19의 “주석 달린 원고”를 제품 전체 방향으로 삼던 결정을 대체한다.
레슨의 읽기·코드 근거 원칙은 유지한다. [기존 결정 이력](design-principles.md)의 #109 SUIT와 #163 팔레트를 유지한다.

| 항목 | 계약 — **[제안]**, 승인 방향을 구체화 |
| --- | --- |
| Surface / 사용자 작업 | 반복 사용하는 학습 앱; 기능에서 기술·개념·실제 코드·다음 학습으로 탐색 |
| Design source / Reference family | #170의 공간 탐색 방향 + 기존 토큰; 소프트웨어 관계를 읽는 2D 지식 지도 |
| Density | 지도에는 선택 대상과 가까운 관계, 자세한 설명은 Context Panel, 레슨은 읽기 중심 |
| Layout | Persistent Navigation / Exploration Canvas / Context Panel; 현재 project·branch·SHA·초점 경로 표시 |
| Create mode | 저장소 연결은 권한·전송 동의를 위한 별도 단계형 페이지 |
| Required states | loading / empty / error / partial / stale / 한도 대기 / 권한 회수 / 삭제 진행 |
| Forbidden tells | 일반 SaaS 통계판·관리 패널·AI 채팅을 중심 경험으로 대체, 네온·과도한 glow·입자·임의 그라데이션·장식 3D |
| Verification | 아래 검토 게이트와 [반응형 검수](responsive-exploration.md); 문서 검토와 실제 렌더 검증 분리 |

## 표면과 깊이

**[확인]** 2026-11-29 [tokens.css](../../apps/web/src/_app/styles/tokens.css)에 라이트·다크 의미 토큰이 있다.
본문/UI는 SUIT, 코드는 시스템 monospace다. 새 팔레트·폰트 패키지를 추가하지 않는다.

| 층 / 요소 | 사용 규칙 — **[제안]** |
| --- | --- |
| 바탕 / 지도 | `background` / `surface`; 읽기를 방해하는 무늬 없이 위치·여백으로 군집 구분 |
| 노드 / 선택 | `elevated` / `selected`; 유형명·제목·근거/갱신 상태, 선택은 `primary` 외곽선과 텍스트로도 구분 |
| 관계 / 조작 경계 | 장식 구분선만 `border`; 의미 있는 선·컨트롤은 대비를 측정한 `muted` 또는 `primary` |
| 검사 / 일시 표면 | Context Panel은 구분 경계, 떠 있는 메뉴에만 얕은 그림자; blur·겹침으로 본문을 흐리지 않음 |
| 글자 / 초점 | `text`, `muted`, `focus`; 라이트 선택면의 작은 글자는 `text` 사용(기존 대비 주의 유지) |

**[제안]** 4/8/12/16/24/32px 간격, 노드 8px·읽기 면 4px 모서리를 초기 후보로 한다.
노드 제목 15–16px, 본문 16–18px·줄높이 1.6–1.8, 코드 14–16px, 읽기 폭 60–75ch.
유형은 이름과 간단한 표식으로 구분하고 색·크기·중심 위치를 중요도나 이해도의 대리값으로 쓰지 않는다.
확대 축소 중 코드 전문을 노드에 넣지 않는다. 깊이는 선택·관계·검사 단계의 위계이며 시점 회전은 없다.

## 화면의 역할

| 경험 | 주요 구성 / 다음 행동 — **[제안]** |
| --- | --- |
| Dashboard / Personal Knowledge Space | 프로젝트의 고정된 자리, 이어 배우기 하나, 최근 근거 있는 발견·변경·복습; 선택 프로젝트로 진입. 장식 통계 제외 |
| Project Overview / Knowledge Atlas | [관계 지도](knowledge-atlas.md)에서 기능·기술·개념·모듈·근거를 제한적으로 펼치고 검사 |
| Feature Detail / Code Anatomy | [코드 흐름](code-anatomy.md)의 단계·분기와 검증된 소스 참조를 연결 |
| Lesson / Contextual Learning | 본문·연습·평가 우선; 이해에 도움이 되는 국소 시각화만 삽입, 지도 복귀 문맥 보존 |
| Progress / Knowledge Growth | 모듈의 평가 버전·시도·복습 이유와 관련 개념을 연결; 방문 노드 수·그래프 크기로 숙련도를 산정하지 않음 |
| 설정·연결·폼 | 표준 React 화면과 컨트롤; 모든 화면을 그래프로 만들지 않음 |

## 검토 게이트

**[확인]** 2026-12-16 아래 1~5는 폐지된 게이트의 이력이며 구현 시작 조건이 아니다. 3~4의 사용자 과제·무모션·모바일 검증은 하지 않은 채(NOT RUN)로 남고, 필요하면 해당 화면 이슈에서 구현 뒤에 실행한다.

1. 구조 검토: 다섯 문서의 경계·화면 책임·관계 의미·복귀 계약을 검토하고 승인/수정 요청을 기록한다.
2. 별도 범위의 합성 fixture 프로토타입: 프로젝트 선택→기능 초점→흐름 근거→레슨→원위치 복귀를 구현한다. 실제 데이터 게이트 #99/#101은 유지한다.
3. 공간 표현이 목록만 읽을 때보다 관계 이해에 도움이 되는지 과제로 확인한다. 현재 위치·되돌아가기·관계 의미·긴 학습 가독성을 관찰한다.
4. 무모션·키보드·모바일에서도 같은 과제를 수행하고 일반 SaaS 패턴 여부를 검수한다. 관찰된 결함·스크린샷·성능 측정·수정 결과를 기록한다.
5. (폐지) 구조와 프로토타입 소유자 검토 후 화면별 구현. 지금은 화면별 이슈로 바로 구현한다.

**[확인]** [#240 owner comment, 2026-12-01](https://github.com/zaewc/unfolding/issues/240)의 게이트 현황(게이트 정의·D1–D6: [#198 구조 검토](https://github.com/zaewc/unfolding/issues/198)):
- 게이트 1(구조 검토): 승인. Atlas(#186)·Timeline(#187) 구조는 승인됐다.
- 게이트 2(합성 fixture 프로토타입): **구조·접근성 검증 통과, 학습 효과 미검증**. fixture 기준 판정이며 지도 vs 목록 사용자 과제, 모바일 실기기 touch, 스크린리더는 **NOT RUN**이다. 선택 노드 삭제 후 복구는 2026-12-09 fixture 기준 PASS로 반영했다([#430](https://github.com/zaewc/unfolding/pull/430), [#240 owner comment](https://github.com/zaewc/unfolding/issues/240#issuecomment-7549217837)).
- **[확인]** 2026-12-09 소유자가 게이트 2를 승인했다([#240 코멘트](https://github.com/zaewc/unfolding/issues/240#issuecomment-7541537919)). 이 승인은 위 NOT RUN 항목을 실행한 것으로 바꾸지 않는다.
- 게이트 3~5: 미완료(3은 NOT RUN). 2026-12-16 게이트 폐지로 더 이상 구현 시작 조건이 아니다.
- 프로토타입 결정: URL 계약 D4는 프로토타입 구현대로 확정(`snapshot`, `focus`, `sel`, `trail`, `exp`, `kind`, `ev`, `scale`, `trace`, `dir`, `from`; 선택·필터·확장은 replace, 초점·검색 진입은 push). 200 노드 가시 시 조밀 지도 compact 레이아웃은 군집화(60 초과)가 부족하다는 사용자 과제 결과가 나올 때까지 보류.
**[확인]** #240 owner comment, 2026-12-01: D3은 빌드 시점 플래그(`UNFOLDING_PROTOTYPE=1`)와 화면별 합성 fixture 라벨을 유지한다. D6은 cfcromn이 Code Anatomy 담당 이슈와 사용자 과제(지도 vs 목록 비교) 진행을 맡는다. **[확인]** [#240 cfcromn comment, 2026-12-01](https://github.com/zaewc/unfolding/issues/240#issuecomment-7299438077): Code Anatomy 담당 이슈는 [#272](https://github.com/zaewc/unfolding/issues/272)다. **[미결정]** 사용자 과제 일정은 참여자가 확정되면 cfcromn이 #240에 게시한다. 합성 fixture 성능 측정은 [수락표](responsive-exploration.md#프로토타입-수락표)에 기록하며 실제 이웃 API 지연은 미측정이다.
