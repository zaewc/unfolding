# Responsive Exploration — 작은 화면에서도 이어지는 탐색

> **[확인]** 2026-11-29 [#170](https://github.com/zaewc/unfolding/issues/170): 모바일은 데스크톱 지도를 축소하는 방식으로 대체하지 않는다.
> **[제안]** 같은 entity ID·관계·선택·복귀 상태를 유지하면서 사용 가능한 공간에 맞게 탐색 표면을 전환한다.
> **[확인]** #240 owner comment, 2026-12-01: **구조·접근성 검증 통과, 학습 효과 미검증**. 아래 표는 합성 fixture 결과와 NOT RUN 항목을 구분한다. 2026-12-09 선택 노드 삭제 후 복구를 fixture PASS로 갱신했다([#240 owner comment](https://github.com/zaewc/unfolding/issues/240#issuecomment-7549217837)).
> 기준: [디자인 시스템](spatial-design-system.md), [상호작용 계약](spatial-interactions.md). 아래 폭은 검수 후보이며 지원 기기 보증이 아니다.

## 영역 전환

| 조건 | 탐색 표면 / 검사 — **[제안]** |
| --- | --- |
| 넓음, 1280px 후보 | persistent navigation 208px / 유동 canvas / inspector 320px. 열고 닫아도 좌표·선택 유지 |
| 중간, 768px 후보 | 축약 navigation / canvas; inspector는 사용자가 여는 별도 표면. 닫으면 원래 대상에 복귀 |
| 좁음, 360/390px 후보 | project·breadcrumb·검색을 위에 유지, 선택 대상과 1-hop 이웃의 국소 지도. 검사는 별도 전체 높이 표면으로 전환 |
| 글자 확대·공간 부족 | 고정 breakpoint보다 실제 콘텐츠 적합성 우선; 지도/관계 목록 전환을 항상 제공 |

**[제안]** 좁은 화면의 지도는 큰 지도를 통째로 축소하지 않는다. 선택한 대상·연결명·다음 이웃을 읽을 크기로 보여준다.
전역 공간 좌표는 유지한 채 국소 viewport만 전환하고 “상위 범위”로 돌아간다. 지도/목록은 같은 관계 데이터와 선택을 사용한다.
관계 목록에서도 유형·방향·근거·확장·초점·검색·Trace가 가능해야 한다. 공간 지도가 유일한 기능 접근 경로가 되어서는 안 된다.
touch와 키보드에서 inspector를 여는 버튼은 항상 보이고 hover 전용 기능은 없다.
좁은 화면 navigation은 메뉴로 접되 현재 프로젝트·위치는 남긴다. inspector는 canvas와 동시에 좁게 나누지 않는다.

## 읽기와 입력

**[제안]** Lesson은 한 열의 설명→관련 코드→연습 순서를 유지하며 평가/제출을 지도 뒤에 숨기지 않는다.
Code Anatomy는 동일한 단계·분기를 순서 목록으로 제공하고 선택 단계 아래 근거를 펼친다.
가로 스크롤은 코드와 명시된 지도 영역 안에 제한한다. 긴 경로는 줄바꿈하며 전체 경로를 확인할 수 있다.
화면 회전·키보드 노출·확대 시 선택·답안·읽던 위치가 보존돼야 한다. resize만으로 전체 배치를 다시 계산하지 않는다.
페이지 세로 스크롤은 유지하며 지도 이동은 명시 모드/지도 내부 조작으로 제한한다. 확대/축소·방향 이동 버튼으로 제스처를 대체할 수 있다.
조작 대상 44px 이상, 본문/보조 글자 대비 4.5:1 이상·필수 경계/초점 3:1 이상을 제품 검수 목표로 둔다. 실제 조합을 측정한다.

## 프로토타입 수락표

**[확인]** [#240의 cfcromn 수락표·성능 요약](https://github.com/zaewc/unfolding/issues/240)(측정 2026-11-30, 확인 2026-12-01): 합성 fixture, Chrome·Playwright+axe, reduced-motion 기준이다. FSD 재구성 후 107장면 × 4폭(360/390/768/1280px) × light/dark = axe 856회 위반 0건, 키보드·겹침·확대 검사 81개 실패 0건으로 보고됐다. 아래는 해당 보고의 결과이며 실기기 검증이 아니다.

| 검수 질문 | 결과 | 관찰된 증거 / 한계 |
| --- | --- | --- |
| 공간이 이해를 돕는가? | NOT RUN | 지도 vs 목록 사용자 과제 미실행; 동일 필터 결과만 확인 |
| 현재 위치를 아는가? | PASS (fixture) | 공통 fixture·project·branch·target SHA 표시, 초점 경로·선택·배율과 breadcrumb |
| 문맥을 잃지 않고 돌아오는가? | PASS (fixture, 키보드만) | Atlas→흐름→trace→레슨→복귀, 새로고침·브라우저 Back에서 문맥 복원. 회전은 viewport resize로만 모사 |
| 관계가 의미 있는가? | PASS (가시 ≤60) / REVISE (200) | 선 종류·문구·방향과 미해결 경계 표시, 200개까지 겹침 0건. 200개는 넓어 50% 배율에서도 pan 필요; 목록은 전체 표시 |
| 오래 읽을 수 있는가? | PASS (fixture) / NOT RUN (코드 diff 읽기) | 긴 경로·심볼 레슨에서 200% 글자·모사 확대 시 넘침/잘림 없음; 임시 CSS 처리 필요 |
| 애니메이션 없이 되는가? | PASS | 모든 검사는 reduced-motion, 자동 재생 없음·pan/zoom 전환 제거 |
| 키보드로 되는가? | PASS | pan/zoom/select/focus/search/filter/expand/collapse·부분 실패 재시도·취소, trace·live 안내, 레슨 단계 제목 focus |
| 모바일 기능이 유지되는가? | NOT RUN | 모바일 실기기 touch·스크린리더 미실행. 360/390px axe·레이아웃만 확인 |
| 일반 SaaS 패턴을 피하는가? | PASS (검토) | 관계 탐색 동작; 대시보드는 이어하기·추천 하나·발견·변경으로 구성 |
| 실패와 규모 변화에도 되는가? | PASS (fixture) | 8개 시스템 상태·화면 상태, 확장 부분 실패·재시도·취소·늦은 응답 무시 확인. **[확인]** 선택 노드 삭제 후 복구는 키보드만 390·1280px에서 PASS([#430](https://github.com/zaewc/unfolding/pull/430), 2026-12-09); 스크린리더·실행 중 snapshot 교체는 NOT RUN |

**[확인]** #240 owner comment, 2026-12-01: 판정은 **구조·접근성 검증 통과, 학습 효과 미검증**이다([게이트 현황](spatial-design-system.md#검토-게이트)). 사용자 과제, 모바일 실기기 touch, 스크린리더, 선택 노드 삭제 후 복구는 NOT RUN으로 유지한다(선택 노드 삭제 후 복구는 아래 2026-12-09 갱신으로 대체).

**[확인]** [#240 owner comment, 2026-12-09](https://github.com/zaewc/unfolding/issues/240#issuecomment-7549217837): #430 머지 후 선택 노드 삭제 후 복구를 fixture 기준 PASS로 반영하고 나머지 NOT RUN은 유지한다.

**[확인]** #240 cfcromn 성능 요약(측정 2026-11-30, 확인 2026-12-01): 총 1k/10k노드·가시 40/200노드, production Chrome에서 초기 load 252–404ms(1x CPU), 683–973ms(4x), heap 5.2–8.6MB였다. 군집·라벨 정리 후 select/pan 27–33ms(1x), 28–72ms(4x), expand 43–49ms(1x), 36–78ms(4x), heap 4.6–8.5MB로 보고됐다. expand는 모사 지연 300ms를 제외하며 실제 이웃 API 지연·payload는 미측정이다. 속도보다 60개 초과 가독성이 한계였다.

**[확인]** #240 owner comment, 2026-12-01: 가시 200개 compact 레이아웃은 지금 만들지 않고 사용자 과제 후 재검토한다. 공통 CSS 수정은 [#261](https://github.com/zaewc/unfolding/issues/261)에서 추적하며 완료 후 프로토타입의 `text-[1rem]`, 대시보드 `!`, Code Anatomy `maxInlineSize` 임시 처리를 제거한다.
