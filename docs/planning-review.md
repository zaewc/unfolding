# M0 설계 교차 검토

> **[확인]** 2026-11-28 제품·아키텍처·디자인 문서 9개와 프로젝트 Skill 3개를 대조했다.
> 출처: 아래 문서·이슈. 검토는 설계 일관성 확인이며 구현·보안·사용성·운영 검증이 아니다.
> **[확인]** 2026-11-28 소유자 #16–#21 결정과 #22 미확인 고지 기록을 마쳤다. M1 골격은 각 이슈에서 진행한다.
> **[확인]** 2026-11-29 #170의 Spatial / Explorative 결정이 #19의 전체 방향을 대체한다. 현재 기준은 [공간 디자인 시스템](design/spatial-design-system.md)이다.
> **[미결정]** 실제 데이터 보관·전송 및 출시 전에 #99 공급자 정책·#101 보관 기한 승인이 필요하다.

## 요구사항 추적

**[확인]** 아래는 2026-11-28 현재 문서가 요구사항을 어디에서 다루는지 확인한 표다.
기능의 실제 동작을 확인했다는 의미가 아니다.

| PRD 요구사항 | 설계 근거 | 대조 결과 |
| --- | --- | --- |
| R01·R02·R14 계정·연결·보안 | [보안](architecture/security-and-privacy.md), [도메인](architecture/domain-model.md) | 서비스 사용자·설치·현재 GitHub 권한의 교집합, 작업·캐시·게시·삭제 경계가 연결됨 |
| R03–R05 분석·근거·정정 | [저장소 분석](architecture/repository-analysis.md), [AI 계약](architecture/ai-architecture.md) | 고정 SHA·blob/범위 검증·사실/추론·사용자 annotation 분리, 미분석 범위 표시 |
| R06 두 학습 경로 | [도메인](architecture/domain-model.md), [화면 명세](design/information-architecture.md) | 공통 모듈·진척도 재사용, 선수 순환 거부, 경로 간 문맥 유지 |
| R07–R09 레슨·평가·진척도 | [사용자 플로우](product/user-flows.md), [도메인](architecture/domain-model.md) | 레슨/평가 버전 고정, 서버 통과 판정, 구버전 Verified와 최신 검증 필요 구분 |
| R10 코드 변경 | [저장소 분석](architecture/repository-analysis.md), [시스템](architecture/system-overview.md) | 역참조 영향·stale·중복/역순·강제 push·branch 전환·오래된 워커 게시 방지 |
| R11 사용량·오류 | [AI 계약](architecture/ai-architecture.md), [시스템](architecture/system-overview.md) | 계정×서비스 큐·보수적 예약·usage unknown·제한 재시도, 실제 단가 재확인 필요 |
| R12·R13 Dashboard·동기 | [화면 명세](design/information-architecture.md), [PRD](product/prd.md) | 오늘의 학습·실제 상태·목표 우선, 보상 유일성·Streak 성과 보존 |
| UI/구조/AI 작업 절차 | [디자인 Skill](../.claude/skills/unfolding-product-design/SKILL.md), [구조 Skill](../.claude/skills/unfolding-architecture/SKILL.md), [AI Skill](../.claude/skills/unfolding-ai-analysis/SKILL.md) | 정본 문서 참조, 조건별 검수·계약, 소유자 결정과 구현 진입 경계 유지 |

## 발견 사항과 이번 수정

**[확인]** 2026-11-28 교차 검토에서 다음 모호성·불일치를 찾아 이 문서와 같은 변경에서 수정했다.

| 우선순위 | 발견 | 수정 |
| --- | --- | --- |
| P1 | 제출 멱등성만으로 새 attempt의 반복 XP 획득을 막지 못함 | 사용자·모듈·보상 종류와 승인 복습 회차의 유일성 규칙; 레슨 재생성으로 자격 초기화 금지 |
| P2 | worker crate 후보가 [#26](https://github.com/zaewc/unfolding/issues/26)의 같은 바이너리 모드와 불일치 | API/worker 실행 모드·프로세스 분리를 명시, 별도 worker crate 후보 제거; 이후 #20 소유자 승인 (2026-11-28) |
| P2 | rubric 버전만 있고 Verified의 통과 기준 소유·버전이 모호함 | 필수 개념·통과 기준을 Assessment 버전에 고정하고 서버 판정; 변경은 새 버전 |
| P2 | User의 외부 자격 소유 설명이 Integration 정의와 충돌 | User는 서비스 식별자, 외부 계정·자격 참조는 Integration 소유로 정리 |
| P2 | Not Started를 시작 상태로 설명 | 미시작·학습 중·연습 완료·해당 버전 평가 통과로 정렬 |

## 결정 기록과 증거의 한계

**[확인]** 2026-11-28 소유자가 “권장안 모두 채택”으로 #16–#21에 답했다.
아래는 반영한 결정이며 구현·운영 검증 완료를 뜻하지 않는다.

| 이슈 | 필요한 답변/확인 |
| --- | --- |
| [#16](https://github.com/zaewc/unfolding/issues/16) | **[확인]** 2026-11-28 소유자 혼합 방식 채택; 체험 수치 상한은 #40에서 검증 |
| [#17](https://github.com/zaewc/unfolding/issues/17) | **[확인]** 2026-11-28 소유자 GitHub App 채택; 앱 등록·최소 권한 검증은 #30 |
| [#18](https://github.com/zaewc/unfolding/issues/18) | **[확인]** 2026-11-28 소유자 A안 채택; 기간·삭제/백업 기한은 #101로 분리 |
| [#19](https://github.com/zaewc/unfolding/issues/19) → [#170](https://github.com/zaewc/unfolding/issues/170) | **[확인]** 2026-11-29 Spatial / Explorative로 전체 방향 대체; 레슨 읽기 원칙·#109 SUIT·#163 팔레트 유지. 구조/프로토타입 검토는 별도 |
| [#20](https://github.com/zaewc/unfolding/issues/20) | **[확인]** 2026-11-28 소유자 기본 스택·모노레포·API/worker 같은 바이너리 모드 채택; #23에서 검증 |
| [#21](https://github.com/zaewc/unfolding/issues/21) | **[확인]** 2026-11-28 소유자 자유 Tutor MVP 제외 채택; 1회성 재설명은 별도 검토 후보 |
| [#22](https://github.com/zaewc/unfolding/issues/22) | **[확인]** 미확인 시 고지 문구를 [보안 정책](architecture/security-and-privacy.md)에 정리; 실제 정책 확인·비공개 전송 승인은 남음 |
| [#99](https://github.com/zaewc/unfolding/issues/99) | **[미결정]** 공식 공급자 정책 확인·소유자의 비공개 코드 전송 승인 |
| [#101](https://github.com/zaewc/unfolding/issues/101) | **[미결정]** 서비스 보관 기간·백업 만료·삭제 완료 기한·처리 지역 |

**[확인]** JEB 공개 문서·모델 목록 확인 결과와 조회 실패는
[AI 문서](architecture/ai-architecture.md)에 2026-11-28 기준으로 기록했다.
최신 기본 단가/한도 조회는 시간 초과되어 용량 숫자를 가정으로 남겼다. 실제 모델 호출은 하지 않았다.

**[제안]** 최초 분석→근거 확인→레슨→평가→변경 반영을 먼저 검증한다.
평가 문항·통과 수치·지원 언어/규모·예산 여유·보관 기한은 해당 이슈에서 검증 후 확정한다.
MVP 용량·품질은 실측 전이며 동시 접속자나 정확도를 약속하지 않는다.

**[확인]** 이번 작업은 Markdown 문서·Skill 작성이다. 서비스 코드·의존성 설치·DB
마이그레이션·프로덕션 호출은 수행하지 않았다. 문서 검사·규칙 리뷰·CI와 달리 실제
화면 렌더·사용성·기기·배포·보안 침투·공급자 과금 검증은 수행하지 않았다.
