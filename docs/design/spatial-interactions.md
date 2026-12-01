# Spatial Interactions — 탐색과 문맥 보존

> **[확인]** 2026-11-29 [#170](https://github.com/zaewc/unfolding/issues/170)의 공간 탐색 동작을 명세한다.
> **[제안]** 읽기 전용 지도를 기본으로 한다. 관계 편집·노드 삭제·임의 재배치는 탐색 동작이 아니다.
> **[확인]** #240 owner comment, 2026-12-01: D4 URL·이력 계약과 D2 CSS transition만 사용하는 방식을 확정했다.
> 기준: [Atlas 상태 경계](knowledge-atlas.md), [반응형 탐색](responsive-exploration.md). 모든 동작은 무모션으로도 완결돼야 한다.

## 동작 계약

| 동작 | 포인터/터치 | 키보드·명시적 컨트롤 | 문맥 결과 — **[제안]** |
| --- | --- | --- | --- |
| Pan | 빈 지도 드래그, 지도 이동 모드에서 한 손가락 이동 | 툴바의 상/하/좌/우 이동 버튼 | viewport만 변경; 노드 좌표·선택은 유지 |
| Zoom | 지도 안 pinch, 페이지 스크롤은 기본 가로채지 않음 | 확대/축소/100%/현재 범위 맞춤 버튼 | 중심 기준 배율 변경, 브라우저 확대 단축키 보존 |
| Select | 노드 누름 | Tab으로 대상 이동, Enter/Space 선택 | inspector 갱신; 자동 focus/확장/학습 완료 없음 |
| Expand | “연결 더 보기” 누름 | 동일 버튼 Enter/Space | 이웃 추가, 기존 좌표 유지·로딩 안내 |
| Collapse | “연결 접기” 누름 | 동일 버튼 | 해당 확장으로만 노출된 이웃 숨김; 다른 경로로 노출된 대상 유지 |
| Focus | “이 대상으로 집중” | 동일 버튼 | 이전 범위를 이력에 저장하고 대상·이웃으로 범위 제한 |
| Trace | 시작 단계·분기 선택 | 순서 목록의 이전/다음·분기 버튼 | 선택 경로 강조와 단계 근거; 런타임 재생 의미 없음 |
| Breadcrumb / Back | 상위 경로·“이전 탐색” | 링크·버튼, 브라우저 뒤로 | 직전 선택·확장·필터·viewport 복원 |
| Search / Filter | 유형·기능·기술·개념 검색/필터 | label 있는 입력·결과 버튼 | 결과 수·숨겨진 선택 안내; 검색만으로 재배치하지 않음 |

**[제안]** 검색 결과 선택은 대상의 초점 경로를 열되 이전 뷰를 이력에 보관한다. 필터 초기화도 제공한다.
선택 대상이 숨겨지면 inspector에 이유와 “필터 해제”를 둔다. 접기로 선택 대상이 사라지면 부모로 선택·focus를 옮겨 알린다.
Select와 Focus는 구분한다. 노드를 눌렀다는 이유로 지도 전체가 움직이거나 상세 페이지로 이동하지 않는다.

## 위치·복귀·저장

**[제안]** 항상 project/branch/SHA, 현재 초점 경로, 선택 이름, 확대율을 확인할 수 있게 한다.
명시적 focus·검색 결과 진입·레슨 이동은 이력 경계이며 pan/zoom의 매 프레임은 browser history에 추가하지 않는다.
**[확인]** [#240 owner comment, 2026-12-01](https://github.com/zaewc/unfolding/issues/240): D4는 프로토타입 URL params `snapshot`, `focus`, `sel`, `trail`, `exp`, `kind`, `ev`, `scale`, `trace`, `dir`, `from`을 확정했다. 선택·필터·확장은 replace, 초점과 검색 진입은 push로 처리한다.
**[제안]** 좌표·코드 발췌는 URL에 넣지 않는다.
레슨 진입 전에 지도 상태를 저장한다. 레슨 완료 후에도 같은 대상·범위·배율로 돌아오고 성취만 서버 결과로 갱신한다.
재접속은 권한·snapshot·ID 유효성을 검증한 뒤 복원한다. 없어진 ID는 가장 가까운 남은 부모로 복귀하며 이유를 알린다.
증분 분석은 현재 화면을 몰래 교체하지 않고 갱신 안내를 띄운다. 새 버전 선택 시 유지된 ID의 위치를 재사용한다.

## 키보드와 focus

**[제안]** Tab 순서는 탐색→검색/툴바→보이는 노드/관계→inspector이며 영역 건너뛰기 링크를 제공한다.
노드의 화살표 키 이동·Delete·연결 생성은 비활성화한다. 키보드 조작은 데이터/좌표를 변경하지 않는다.
검색·코드 입력 중 전역 문자 단축키를 가로채지 않는다. Escape는 일시 메뉴/검사 표면을 닫고 여는 컨트롤에 focus를 돌린다.
데스크톱의 상시 inspector는 focus trap이 없다. 사용자 요청으로 연 modal만 focus를 가두고 닫을 때 복원한다.
보이지 않는 노드에 focus가 가면 즉시 가시 범위로 옮기되 reduced-motion에서는 애니메이션을 쓰지 않는다.
유형·이름·관계명·검증/갱신 상태를 읽을 수 있는 목록을 함께 제공하고, 비동기 결과/오류는 적절한 live 안내를 한다.
**[확인]** 2026-11-29 [React Flow 접근성 문서](https://reactflow.dev/learn/advanced-use/accessibility)는 기본 노드 이동·삭제 안내도 포함한다.
**[제안]** 제품의 읽기 전용 동작과 한국어 ARIA 안내를 일치시키고 라이브러리 기본값만으로 접근성 통과를 선언하지 않는다.

## 전환과 Motion 평가

**[확인]** 2026-11-29 [MotionConfig](https://motion.dev/docs/react-motion-config)는 `reducedMotion="user"`로 설정을 따르며,
[useReducedMotion](https://motion.dev/docs/react-use-reduced-motion)은 설정 변경에 맞춰 동작을 조절한다. [현재 앱](../../apps/web/package.json)에는 Motion이 없다.
**[확인]** #240 owner comment, 2026-12-01: D2는 CSS transition만 사용하는 현재 방식으로 확정했다.
**[제안]** 전환 120–180ms는 초기 후보이며 상시 맥동·선 흐름·관성/시차 효과는 쓰지 않는다.
reduced-motion 및 무모션 모드에서는 pan/focus 확대 이동과 패널 전환을 즉시 처리한다. 로딩·완료·관계 변화는 텍스트로도 전달한다.
**[확인]** #240 owner comment, 2026-12-01: fixture 키보드·무모션 검증은 통과했으나 모바일 실기기 touch·스크린리더 검증은 NOT RUN이다.
