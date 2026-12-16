# 디자인 원칙과 검수 기준

> **[확인]** 2026-11-29 [#170](https://github.com/zaewc/unfolding/issues/170)의 **B. Spatial / Explorative**가 #19의 제품 전체 방향을 대체한다.
> 범위: 결정 변경·기존 토큰/폰트 이력·검수 원칙. 현재 설계 기준은 [공간 디자인 시스템](spatial-design-system.md)이다.
> **[확인]** 2026-12-16 구조·프로토타입 검토 게이트는 폐지했다. **[미결정]** 공간 UI의 렌더·접근성·사용성 검증은 남아 있다. 아래 준비 화면 검증과 구분한다.

## 사용자 목적과 방향 비교

**[제안]** 표면은 반복 사용하는 학습 앱과 개발 문서다. 사용자는 “이 코드에서 이 개념이
어떻게 쓰이는가”를 확인하고 다음 연습으로 이동한다. 마케팅 Hero나 관리용 통계판을 학습 화면에 넣지 않는다.

| 방향 | 가치 | 비용 | 판단 |
| --- | --- | --- | --- |
| Spatial / Explorative | 기능·기술·개념·코드의 관계를 공간과 점진 공개로 탐색 | 안정 배치·복귀·작은 화면 탐색 검증 필요 | **[확인]** 2026-11-29 #170 소유자 방향 고정 |
| 주석 달린 원고 | 설명과 코드의 관계·근거가 가깝고 읽기 위계가 분명함 | 제품 전체 탐색 구조를 대체하지 못함 | **[확인]** #19의 과거 채택; #170으로 전체 방향 대체, 레슨 읽기 원칙 유지 |
| IDE형 작업대 | 파일/심볼 탐색이 익숙함 | 학습자가 도구 조작에 집중, 소형 화면 부담 | 깊은 근거 탐색에만 제한 검토 |
| 게임형 학습 지도 | 다음 단계·성취가 눈에 띔 | 장식·보상·진행률이 이해도를 대체할 위험 | 목표·복습 피드백만 차용 |

## 시각 계약

**[제안]** 구현 전 화면별로 이 계약과 [공간 설계 계약](spatial-design-system.md)을 구체화한다. 충돌 시 #170의 방향이 우선한다.

| 항목 | 제안 |
| --- | --- |
| Surface·사용자 작업 | 학습 앱/개발 문서; 근거 읽기→연습→이해도 확인 |
| Reference family | 개발 문서의 읽기 위계와 반복 앱의 차분한 탐색; 특정 브랜드 복제 없음 |
| Design source | #170 공간 탐색 방향, #109 SUIT·#163 팔레트; 공간 UI·시안 검증은 아직 없음 |
| Density | 지도는 국소 관계와 점진 공개, 목록은 비교 가능한 행, 레슨은 읽기 중심 |
| Layout | Navigation / Exploration Canvas / Context Panel; 레슨은 본문·코드 중심, 반응형은 국소 지도·목록 전환 |
| Create mode | 저장소 연결은 권한·전송 동의가 있는 별도 단계형 페이지; Dashboard 옆 상시 폼 없음 |
| Required states | loading/empty/error/partial/stale/한도 대기/권한 회수/삭제 진행 |
| Forbidden tells | 일반 SaaS 통계판·AI 채팅으로 대체, 장식 3D·네온·입자·과도한 glow, 가짜 성취·모든 콘텐츠 카드화 |
| Verification | 구현 단계에서 데스크톱·좁은 화면·키보드·대비·오류/빈 상태의 실제 렌더 검수 |

## 타이포·색·공간 기준과 변경 이력

**[확인]** 2026-11-28 소유자는 #19에서 IBM Plex Sans KR/Mono를 채택한 뒤,
추가 요청 [#109](https://github.com/zaewc/unfolding/issues/109)에서 제공한 `fonts/` 사용으로 변경했다.
본문·UI는 로컬 SUIT, 코드는 시스템 monospace를 사용한다. 제공 파일에는 별도 monospace가 없다.
현재 팔레트는 아래 #163, 탐색 레이아웃·깊이는 #170의 공간 디자인 시스템을 따른다. 아래 이전 값은 변경 이력이다.
**[제안]** 구현 시
한국어 설명·영문 심볼·숫자가 섞인 실제 레슨으로 글리프·줄바꿈·가독성을 비교한다.
폰트 로드 실패 시 system sans/monospace fallback을 쓴다.
특정 폰트를 쓰는 것만으로 제품 정체성이 생긴다고 보지 않는다.

**[확인]** 2026-11-28 [제공된 폰트](../../fonts)의 OpenType name·OS/2 테이블을 읽어
SUIT·굵기 100–900의 OTF 9개와 SIL OFL 1.1 표기를 확인했다. 원본 파일 합계는 3,154,320바이트다.
[공식 라이선스](https://github.com/sun-typeface/SUIT/blob/main/LICENSE)를
[fonts/OFL.txt](../../fonts/OFL.txt)에 보존한다. 바이너리를 수정하거나 외부 폰트 패키지를 추가하지 않는다.
`next/font/local`로 제공하고 9개 굵기 전체를 미리 받지 않도록 preload를 끈다.

**[확인]** 2026-11-28 로컬 프로덕션 빌드·타입 검사를 통과했고 HTML·생성 CSS와
9개 폰트의 HTTP 200·원본 SHA-256 일치·font preload 없음을 확인했다.
흰 표면 위 본문·보조 텍스트·녹색 강조의 계산 대비는 각각 15.43·6.94·7.76이다.
**[미결정]** 브라우저 호스트 미가용·네이티브 UI 시간 초과로 데스크톱/390px 렌더와
실제 계산 스타일은 확인하지 못했다. HTTP·CSS 검사를 시각 검수 통과로 해석하지 않는다.

**[제안]** 본문 16–18px·줄높이 1.6–1.8, 보조 정보 13–14px, 코드 14–16px를
초기 실험 범위로 한다. 제목·본문·근거의 크기/굵기/간격으로 위계를 만들고 코드 외 UI 전체를 monospace로 만들지 않는다.

**[제안]** 깨끗한 흰 표면 `#FFFFFF`, 본문 잉크 `#20252B`, 보조 텍스트 `#505B65`,
행동 강조 `#245C4A`를 출발점으로 비교한다. 테두리·선택·focus·오류·stale은 의미별 토큰을
갖는다. 실제 조합의 대비는 구현 후 측정하며 이 값만으로 접근성을 보장하지 않는다.
색만으로 정답·오류·검증·신선도를 전달하지 않는다. dark theme는 아래 #163의 팔레트와 대비 계산으로 도입했다.

**[확인]** 2026-11-29 #27: 위 색·폰트를 [apps/web/src/_app/styles/tokens.css](../../apps/web/src/_app/styles/tokens.css)의 Tailwind v4 `@theme` 토큰
(surface·ink·ink-muted·border-control·accent·focus·error 등)으로 옮겼고 `globals.css`는 토큰만 참조한다.
Tailwind 4.3.5는 theme·utilities 레이어만 불러온다. 로컬 `next build` 산출 CSS에 preflight가 없고 모든 토큰 변수가 들어 있음을 확인했다(공식 문서 대조는 하지 않았다 **[추론]**).
기존 화면 스타일이 바뀌지 않는다는 점은 렌더된 계산 스타일(글자·배경·버튼·오류 색, 여백)이 기존 hex 값과 같음을 로컬 헤드리스 Chrome 측정으로 확인했다(수동, 저장소에 스크립트 없음).
계산 대비: 본문 15.43·보조 6.94·강조 7.76·강조 버튼 글자 7.76·오류 8.48·컨트롤 테두리 6.94·hover 위 본문 13.87 (모두 4.5 이상).
**[확인]** 2026-11-29 [#152](https://github.com/zaewc/unfolding/issues/152): 소유자가 다크 팔레트를 제공해 dark 도입이 결정됐다(아래 #163). stale 토큰은 값이 정해지지 않아 만들지 않았다. 자동 접근성 검사(axe-core)는 #27에서 도입했다([개발 문서](../development.md)).

**[확인]** 2026-11-29 #155·#160: 소유자가 제공한 로고를 적용했다. 라이트 모드는 어두운 글자 워드마크(`logo-wordmark-dark.png`)를 흰 헤더에 둔다.
흰 글자 워드마크(`logo-wordmark.png`)는 어두운 표면용이라 다크 모드에서 쓴다(#163). U 심볼은 `app/icon.png`·`apple-icon.png`·`favicon.ico`다.
헤드리스 Chrome으로 데스크톱·390px 여섯 상태의 가로 넘침 없음과 로고 표시를 확인했다(수동). 탭 아이콘의 실제 브라우저 표시와 로고 원본 파일·라이선스 보관 위치는 확인하지 않았다 **[미결정]**.

**[확인]** 2026-11-29 #163: 소유자가 제공한 팔레트를 토큰으로 적용했다(`tokens.css`). 위의 초기 후보 색(녹색 강조 등)은 이 팔레트로 대체됐다.
브랜드: Primary Blue `#1438F5`·Periwinkle `#6264F5`·Deep Indigo `#1725B5`·Soft Lavender `#E9E9FF`·Midnight Navy `#141824`.
라이트: 배경 `#FFFFFF`·Surface `#F8FAFF`·Elevated `#FFFFFF`·Primary `#1438F5`·텍스트 `#141824`·보조 `#64748B`·테두리 `#E5E7F0`·선택 `#E9E9FF`.
다크: 배경 `#0B0F1A`·Surface `#141824`·Elevated `#1B2233`·Primary `#7A8CFF`·텍스트 `#F8FAFF`·보조 `#9CA3AF`·테두리 `#2D3548`·선택 `#222A50`.
시스템 설정(`prefers-color-scheme`)을 따르며 수동 전환은 없다. 헤더 로고는 다크에서 흰 글자판으로 바뀐다.
**[제안]** 팔레트에 없는 값은 직접 정했다: 라이트 오류 `#8A2C2C`(기존 값), 다크 오류 `#FF9B9B`, 버튼 hover(라이트 Deep Indigo, 다크 `#9AA7FF`), Primary 위 글자(라이트 흰색, 다크 `#0B0F1A`).
계산 대비(라이트 / 다크): 텍스트·배경 17.71 / 18.32, 보조·배경 4.76 / 7.54, 보조·Surface 4.56 / 6.98, Primary·배경 7.21 / 6.40, Primary 위 글자 7.21 / 6.40, 오류·Surface 8.12 / 8.78.
**[확인]** 주의: 보조 텍스트가 선택 배경 위에서는 라이트 3.98로 본문 기준 4.5에 못 미치므로 선택 배경 위에는 보조 텍스트를 쓰지 않는다. 테두리 `#E5E7F0`은 배경과 1.23(라이트)·1.56(다크)이라 구분선에만 쓰고, 버튼 같은 조작 요소의 경계는 보조 색(4.76 / 7.54)을 쓴다.
라이트·다크를 헤드리스 Chrome으로 데스크톱·390px에서 렌더해 배경·글자·버튼 색과 로고 전환, 가로 넘침 없음을 확인했다(수동). 키보드 이동·초점 표시와 실제 OS 다크 모드 전환은 확인하지 않았다 **[미결정]**.

**[제안]** 공간은 4/8/12/16/24/32px를 기본 후보로 하고(Tailwind 간격 단위 1·2·3·4·6·8에 해당) 본문은 적정 행 길이를 유지한다.
목록은 행, 레슨은 읽기 면, 평가는 문항·답변 영역으로 콘텐츠에 맞게 구성한다.
얕은 모서리·구분선은 필요한 경계에만 쓰고 모든 요소에 둥근 카드·그림자·아이콘 칩을 반복하지 않는다.
움직임은 상태 변화 안내에 한정하고 reduced-motion에서는 비필수 동작을 생략한다.

## 카피와 피드백

**[제안]** “오늘 인증 흐름을 살펴보세요”, “근거 코드 보기”, “분석 다시 시도”처럼
현재 대상과 행동을 쓴다. 과장·의미 없는 AI 수식어·허구의 사용자 수·성능 수치를 쓰지 않는다.
Verified는 “이 버전의 평가 통과”로 설명한다. 재분석·한도·권한 실패는 원인과 다음 행동을 제시한다.
Streak이 끊겨도 죄책감을 주거나 기존 성취를 박탈하지 않는다.

## 외부 Skill 조사 — 2026-11-28

**[확인]** 아래 원문을 읽고 참고했다. 다운로드한 코드·스크립트는 실행하거나 설치하지 않았다.

| 자료 | 확인·추출 | 적용 범위 |
| --- | --- | --- |
| [unslop SKILL](https://github.com/claudiusararu/unslop-ui-skill/blob/main/.claude/skills/no-ai-slop/SKILL.md), [TELLS](https://github.com/claudiusararu/unslop-ui-skill/blob/main/TELLS.md), [MIT](https://github.com/claudiusararu/unslop-ui-skill/blob/main/LICENSE) | 무심한 기본값·동일 카드 반복·장식 슬롯·가짜 증거 검수 | 원칙만 자체 문구로 정리; 특정 색·폰트의 절대 금지는 채택하지 않음 |
| [no-slop-ui SKILL](https://github.com/LeoStehlik/no-slop-ui/blob/master/SKILL.md), [체크리스트](https://github.com/LeoStehlik/no-slop-ui/blob/master/references/banned-patterns.md), [MIT](https://github.com/LeoStehlik/no-slop-ui/blob/master/LICENSE) | 작업 화면의 절제·실제 상태·일관성 | 저자 선호 스택·설치 명령·고정 레이아웃은 도입하지 않음 |
| [Anthropic Frontend Design](https://claude.com/marketplace/plugins/frontend-design), [공식 소스](https://github.com/anthropics/claude-plugins-official/tree/main/plugins/frontend-design) | 목적·사용자·미학 방향을 구현 전에 선택 | 강한 모션·장식보다 학습 가독성을 우선 |
| [Agent Skills 문서](https://platform.claude.com/docs/en/agents-and-tools/agent-skills/overview) | metadata→절차→필요한 참조의 단계적 로드 | 프로젝트 Skill에서 절차와 조건별 검수 참조를 분리 |

**[확인]** 2026-11-28 로컬 Claude 설치 registry의 plugin 이름 목록에는 frontend-design이
없었다. [공식 설치 안내](https://code.claude.com/docs/en/plugins/install)에 따르면
`/plugin install frontend-design@claude-plugins-official`로 상세·범위 선택을 연다.
이번 작업은 조사이며 설치·활성화하지 않았다. 도입 시 구성·권한·스크립트를 다시 검토한다.

**[추론]** 외부 자료는 타이포 혼합·비대칭·모션·기본 폰트 등에서 서로 다른 규칙을 둔다.
이를 동시에 강제하면 모순이 생긴다. 제품 요구·접근성·승인된 방향이 우선이며, 원문/자산의
실질적 복사가 필요해지면 라이선스 고지와 코드 보안 검토를 해당 도입 PR에서 수행한다.

## 검수 판정

**[제안]** 첫 시안을 확정으로 보지 않는다. 실제 레슨·긴 경로·오답·빈 프로젝트·stale·
한도 대기를 넣고, 사용자 작업을 방해하는 항목은 수정 후 다시 검수한다.

1. 첫 화면에 개념·실제 코드 위치·다음 행동이 보이는가.
2. 설명의 SHA·근거·추론·최신 여부를 장식보다 쉽게 찾는가.
3. 기능·기술을 오가도 학습 문맥과 진척도가 유지되는가.
4. 좁은 화면·확대·키보드·focus·상태 안내에서 읽기와 제출이 가능한가.
5. 실제 데이터가 없는 수치·그래프·시안 placeholder가 운영 데이터처럼 보이지 않는가.
6. 토큰·타이포·상태·상호작용이 같은 의미에 일관되게 적용되는가.

**[미결정]** 화면 렌더·사용성·대비 검수는 UI가 생긴 뒤 수행한다. 이 문서의 존재를
시각 QA 통과로 보고하지 않는다.
