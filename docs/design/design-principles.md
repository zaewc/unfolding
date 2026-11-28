# 디자인 원칙과 검수 기준

> **[제안]** “주석 달린 원고”: 실제 코드·개념 설명·근거를 함께 읽고 연습하는 학습 환경.
> 범위: 방향 비교·시각 계약·검수 기준·외부 Skill 조사. 화면·토큰·폰트 설치는 하지 않는다.
> **[미결정]** 최종 방향·타이포·색상은 [#19](https://github.com/zaewc/unfolding/issues/19) 승인 대상이다.

## 사용자 목적과 방향 비교

**[제안]** 표면은 반복 사용하는 학습 앱과 개발 문서다. 사용자는 “이 코드에서 이 개념이
어떻게 쓰이는가”를 확인하고 다음 연습으로 이동한다. 마케팅 Hero나 관리용 통계판을 학습 화면에 넣지 않는다.

| 방향 | 가치 | 비용 | 판단 |
| --- | --- | --- | --- |
| 주석 달린 원고 | 설명과 코드의 관계·근거가 가깝고 읽기 위계가 분명함 | 좁은 화면에서 근거 위치 전환을 설계해야 함 | 기본 제안 |
| IDE형 작업대 | 파일/심볼 탐색이 익숙함 | 학습자가 도구 조작에 집중, 소형 화면 부담 | 깊은 근거 탐색에만 제한 검토 |
| 게임형 학습 지도 | 다음 단계·성취가 눈에 띔 | 장식·보상·진행률이 이해도를 대체할 위험 | 목표·복습 피드백만 차용 |

## 시각 계약

**[제안]** 구현 전 화면별로 이 계약을 구체화하고 #19의 승인된 방향을 따른다.

| 항목 | 제안 |
| --- | --- |
| Surface·사용자 작업 | 학습 앱/개발 문서; 근거 읽기→연습→이해도 확인 |
| Reference family | 개발 문서의 읽기 위계와 반복 앱의 차분한 탐색; 특정 브랜드 복제 없음 |
| Design source | 이 문서의 제안; 기존 UI·승인된 시안은 아직 없음 |
| Density | 본문은 읽기 중심, 기능/기술 목록은 비교 가능한 행 단위 |
| Layout | 레슨 본문과 연결 코드; 넓을 때만 근거 보조 영역, 좁으면 본문 흐름 안에서 전환 |
| Create mode | 저장소 연결은 권한·전송 동의가 있는 별도 단계형 페이지; Dashboard 옆 상시 폼 없음 |
| Required states | loading/empty/error/partial/stale/한도 대기/권한 회수/삭제 진행 |
| Forbidden tells | 가짜 XP·통계·완료 그래프, 모든 콘텐츠 카드화, 학습 내부 Hero, 근거를 숨긴 장식 |
| Verification | 구현 단계에서 데스크톱·좁은 화면·키보드·대비·오류/빈 상태의 실제 렌더 검수 |

## 타이포·색·공간 제안

**[제안]** 본문은 IBM Plex Sans KR, 코드는 IBM Plex Mono를 후보로 한다.
한국어 설명·영문 심볼·숫자가 섞인 실제 레슨으로 글리프·줄바꿈·가독성을 비교한다.
미선택 시 system sans/monospace fallback을 쓴다. 폰트 라이선스·용량·배포 방식은 도입 이슈에서 확인한다.
특정 폰트를 쓰는 것만으로 제품 정체성이 생긴다고 보지 않는다.

**[제안]** 본문 16–18px·줄높이 1.6–1.8, 보조 정보 13–14px, 코드 14–16px를
초기 실험 범위로 한다. 제목·본문·근거의 크기/굵기/간격으로 위계를 만들고 코드 외 UI 전체를 monospace로 만들지 않는다.

**[제안]** 깨끗한 흰 표면 `#FFFFFF`, 본문 잉크 `#20252B`, 보조 텍스트 `#505B65`,
행동 강조 `#245C4A`를 출발점으로 비교한다. 테두리·선택·focus·오류·stale은 의미별 토큰을
갖는다. 실제 조합의 대비는 구현 후 측정하며 이 값만으로 접근성을 보장하지 않는다.
색만으로 정답·오류·검증·신선도를 전달하지 않는다. dark theme는 별도 대비 검증 후 도입한다.

**[제안]** 공간은 4/8/12/16/24/32px를 기본 후보로 하고 본문은 적정 행 길이를 유지한다.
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
