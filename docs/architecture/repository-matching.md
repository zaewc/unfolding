# Repository Discovery & Matching — 사용자 확인 연결

> **[제안]** 상태 Proposed. 문서의 경험을 권한 있는 저장소 후보에 연결하고 사용자가 commit·범위를 확인한다.
> **[확인]** 2026-11-29 [로그인 코드](../../crates/app/src/auth.rs)·[도메인](domain-model.md)·기존 이슈 #30/#31/#33을 확인했다. 매칭 서비스는 없다.
> **[미결정]** #181 신뢰등급·재확인 계약, #182 확인 UX, #178 정책. 모델 점수로 연결을 자동 확정하지 않는다.

## 배경과 문제 / 목표 / 비목표

**[제안]** 같은 프로젝트명·기술 스택·README는 잘못된 repo를 가리킬 수 있고 로그인한 사용자가 조직의 모든 repo에 접근할 수 있는 것도 아니다.
목표는 다대다 후보·근거·불확실성·사용자 판정을 고정 revision과 함께 보존하는 것이다.
검색 엔진 크롤링·외부 URL 자동 방문·저장소 쓰기·임의 repo 전체 사전 분석·사용자 저자 판정은 비목표다.

## 기능 요구사항 / 후보 전략

| 전략 | 사용 범위 / 한계 — **[제안]** |
| --- | --- |
| 문서의 명시 GitHub URL | 우선 후보, provider API의 안정 repo ID로 정규화·접근 재확인; URL 존재만으로 연결 확정 금지 |
| 연결 계정/설치 repo 목록 | 현재 사용자 접근과 선택 설치 범위의 교집합만; #31 재사용, 전부 자동 분석하지 않음 |
| 프로젝트명↔repo명 | 정규화된 문자열 유사도는 후보 생성 신호; 이름 변경·동명이인·fork 오탐 표시 |
| README/설명 의미 | 권한 있는 최소 발췌만 비교; 정적 키워드 우선, AI 해석은 근거와 비용 상한을 가진 보조 신호 |
| 기술/의존성 | 이미 있는 snapshot/manifest 관찰 재사용; 설치와 실사용을 구분하고 흔한 스택 일치에 과신하지 않음 |
| 기능/소스 구조 | 이미 권한 있게 분석한 결과만 비교; 없으면 “비교 전”이며 순위를 위해 모든 repo를 먼저 수집하지 않음 |
| 사용자 수동 지정 | 어떤 후보도 맞지 않을 때 ID/URL·범위 지정, 동일 권한/형식 검사와 명시 확인 적용 |

## 제안 설계 / 스키마

**[제안]** 입력=owner·검토된 experience/claim revision·허용 repo 집합·선택 범위·discovery/config version.
`MatchCandidate {id, experience_revision, repository_id?, project_id?, signals:[{kind,reference_ids,reason}], confidence_band,
status, unavailable_reason?, target_commit?, subpaths[], candidate_version}`를 제안한다.
신뢰등급 high/medium/low는 근거 강도·충돌 설명이며 통계적으로 보정된 확률이 아니다. 숫자 확률/자동 확정 임계값은 측정 전 쓰지 않는다.
`MatchRevision {id, owner, experience_revision, project_id, repository_id, target_commit, branch, subpaths,
reviewer_user_id, confirmed_at, decision, consent_revision, generation}`은 불변 확인 기록이다.
scope/subpath는 정규화·경계 검사하며 symlink/경로 탈출을 허용하지 않는다. 새 Project 생성/접근 계약은 기존 Projects 이슈와 통합한다.

## 상태와 사용자 확인

**[제안]** 후보는 discovered→pending_confirmation→confirmed/rejected, 근거 충돌은 conflicting, 입력/권한 변화는 needs_reconfirmation.
“후보 없음”, “아직 비교하지 않음”, “접근 불가”, “삭제 확인”을 구분한다. 404만으로 삭제를 확정하거나 접근 불가 repo의 비공개 존재를 노출하지 않는다.
사용자는 후보별 이유·사용 가능한 근거·미확인 범위와 선택 commit/subpath를 보고 수용/수정/기각/다중 선택/보류한다.
매칭 확인은 외부 AI 전송 동의와 별개다. 확인한 사용자·시각·입력 revision·범위가 남아야 하며 변경 시 오래된 확인 제출을 거부한다.
확인되지 않은 후보는 코드 수집·Evidence-supported 게시·개인화 학습의 확정 문맥으로 사용하지 않는다.
입력 문서/경험 검토, 후보 비교, 범위/SHA와 비용/전송 확인, 완료/보류의 접근 가능한 흐름을 #182에서 프로토타입 검토한다.

## 다중 repo·monorepo·조직

**[제안]** Experience↔기존 Project 연결을 여러 개 만든다. 여러 repo가 한 제품을 이뤄도 Project의 단일 repo/branch 분석 경계를 바꾸지 않는다.
monorepo의 여러 경험은 같은 Project와 다른 subpath 범위를 참조하며 별도 성취 정체성을 자동 생성하지 않는다.
조직/팀 저장소 접근은 사용자의 참여·작성 기여 증거가 아니다. fork·거울 저장소·공유 템플릿은 후보 이유와 원본 관계를 표시한다.
저장소 이동/rename은 안정 provider ID로 추적한다. ID·선택 scope·문서 주장이 바뀌면 확인을 다시 받는다.
head 이동은 확인한 commit을 몰래 변경하지 않고 새 분석/근거 재검토 대상으로 안내한다. 삭제/권한 상실은 현재 열람·호출·게시를 즉시 차단한다.

## 비기능 / 실패·재시도·캐시

**[제안]** 후보 수·설명 발췌·AI 호출·전체 대기시간을 제한하고 목록/검색의 pagination·취소·부분 실패를 제공한다.
GitHub 일시 오류·명시 rate limit만 상한 있는 backoff, 권한/형식 오류는 재연결/입력 수정으로 복구한다.
후보 탐색은 background job, 사용자 확인은 짧은 API transaction이다. owner·generation·현재 접근을 요청·claim·외부 호출·게시마다 검사한다.
cache/dedupe=owner+허용 repo 집합 version+experience revision+snapshot 집합+discovery/prompt/model/config version.
기존 repo 분석은 같은 project/권한 경계에서 SHA/analyzer/config가 맞을 때만 재사용한다. 다른 사용자의 blob/hash hit로 분석을 공유하지 않는다.
문서·사용자 수정·접근집합·후보 알고리즘 변경은 후보를 재계산하고 confirmed 기록을 덮지 않는다. 새 판정은 새 MatchRevision이다.
취소·해제·삭제는 generation을 올리고 in-flight 게시·상태 복원을 막는다. 비용/usage는 기존 AI 원장으로 귀속시킨다.

## 보안 / 대안 / trade-off

**[제안]** GitHub URL은 문자열로 해석한 뒤 허용 host/scheme·정규 repo path만 처리한다. 사용자 링크·redirect·IP를 server fetch 대상으로 삼지 않는다.
실제 repo 조회는 고정된 provider API adapter를 통하며 설치 토큰·사용자 접근 범위를 검사한다. query·fragment/위장 host·경로 탈출 fixture를 둔다.
README·설명·소스는 prompt injection 데이터이며 모델에 연결 확정/도구 실행 권한을 주지 않는다.
URL/수동 지정만 제공하는 대안은 안전·저비용이나 탐색 편의가 낮다. 초기 보수적 후보 생성과 fallback으로 유지한다.
임베딩 검색은 규모가 커질 때 후보일 뿐 현재 adapter에 없다. 서비스 지원 발견만으로 도입/PII 전송이 승인된 것은 아니다.
전 repo 사전 AI 비교는 비용·권한 범위를 확대해 기본 전략에서 제외한다.

## 의존성 / 위험 / 수락 기준

**[제안]** #177/#178 → #179/#180 → #181 → #182 → #183, 기존 #30/#31/#33/#46에 연결한다.
위험은 동명이름 오연결·접근 범위 누출·fork 기여 오인·확인 후 revision 경합이다.
수락 fixture: 명시 URL·동명이름·틀린 URL·none·수동·여러 repo·monorepo·조직/fork·삭제/권한 소실·rename·head/문서 변경·중복 확인·취소.
후보 recall/오탐·사유 정확도·사용자 정정·무단 수집 0건을 검토하고 수치 목표는 corpus 실측 후 정한다.

## 미결정 질문

**[미결정]** #181 후보 등급/신호 가중·허용 scope·재확인 정책, #182 모바일/키보드 판정 흐름, #178 발췌/후보 보관 기한.
정책·도메인·GitHub 실제 수집 계약·프로토타입 검토 전 production 연결은 시작하지 않는다.

## 후보 상태 전이와 재확인 조건 (#181)

**[제안]** 상태 전이는 닫힌 집합이며 아래 외 경로로 `confirmed`가 되지 않는다.

| 현재 | 사건 | 다음 |
| --- | --- | --- |
| discovered | 권한 교집합 확인 통과 | pending_confirmation |
| discovered | 현재 접근 없음 | `unavailable(access_lost)`; 비공개 존재 비노출 |
| pending_confirmation | 사용자 확인(commit·subpath 고정) | confirmed + MatchRevision 생성 |
| pending_confirmation | 근거 충돌 | conflicting; 충돌 근거를 함께 표시 |
| confirmed | repo ID 변경·scope 변경·문서 주장 정정·동의 철회 | needs_reconfirmation |
| confirmed | head 이동 | 상태 유지, “새 분석 가능” 안내; 확인 commit 변경 금지 |
| confirmed | 접근 상실·삭제 확인 | 즉시 열람/호출/게시 차단, `unavailable` 사유 기록 |
| any | 사용자 기각 | rejected(판정 이력 보존) |

**[제안]** 재확인 필요 조건: 안정 provider repo ID 변경, subpath/branch 변경, 연결된 Claim revision 정정, 설치 범위 축소, 확인 후 consent_revision 변화.
404/403만으로 “삭제”를 확정하지 않고 `unavailable(unknown)`으로 두며 정기 재확인에서 해소한다. 접근 상실 후 복구되면 이전 확인을 자동 재활성화하지 않고 재확인을 요구한다.

## 순위 신호 규칙

**[제안]** 신호는 후보를 만드는 근거이지 확정이 아니다. 신뢰등급은 아래 규칙으로만 올린다.

| 등급 | 조건 |
| --- | --- |
| high | 정규화된 명시 URL이 접근 가능한 repo ID와 일치하고 충돌 신호가 없음 |
| medium | 이름·README·기술 신호 중 둘 이상이 독립적으로 일치하나 명시 URL 없음 |
| low | 단일 약한 신호(이름 유사 등) 또는 충돌 신호 존재 |

**[제안]** 같은 이름이 여러 repo(동명이인·fork)면 모두 후보로 두고 high로 올리지 않는다. 등급은 확률이 아니며 자동 확정에 쓰지 않는다.

## 입력 검증

**[제안]** URL은 문자열 후보로 파싱·정규화만 하고 서버가 방문하지 않는다. `github.com` 이외 호스트·userinfo·비표준 포트·경로 탈출 형태는 거부하거나 수동 지정으로 보낸다.
subpath는 정규화 후 repo 루트 안에 있음을 검증하고 `..`·절대 경로·symlink 경유를 허용하지 않는다.

## 합성 fixture 계획

**[제안]** 합성 repo 메타데이터와 문서만 쓰고 실제 사용자 데이터·비공개 코드는 쓰지 않는다.

| # | 시나리오 | 기대 |
| --- | --- | --- |
| M1 | 유사 이름 repo 두 개(동명이인) | 모두 후보, high 없음, 사용자 선택 필요 |
| M2 | repo rename·이동 | 안정 ID로 추적, ID/scope 변경 시에만 재확인 |
| M3 | repo 삭제 또는 접근 상실 | `unavailable`, 열람 차단, 404만으로 삭제 단정 안 함 |
| M4 | fork와 원본 | 원본 관계 표시, 조직 접근을 기여 증거로 쓰지 않음 |
| M5 | 한 경험이 repo 여러 개 | MatchRevision 여러 개, Project 경계 유지 |
| M6 | monorepo 일부 | subpath 범위만, 새 Project 미생성 |
| M7 | 확인 후 head 이동 | 확인 commit 유지, 새 분석 안내 |
| M8 | 변조 URL(userinfo·타 호스트·`..`) | 거부/수동 지정, 서버 방문 없음 |
| M9 | 오래된 확인 제출(입력 revision 변경 후) | 제출 거부 |
| M10 | 접근 복구 | 자동 재활성화 없이 재확인 요구 |

## 검토 판정 (#181)

**[추론]** 상태 전이·신호 규칙·fixture는 #181 수락 기준(유사 이름·이동/삭제/접근 상실·fork·다중 repo·monorepo·head 변경과 재확인 조건)을 문서 수준에서 대응한다.
**[미결정]** 신호별 가중·등급 임계의 측정, 정기 재확인 주기와 API 비용 상한은 구현 이슈에서 정한다.
**NOT RUN**: 실제 GitHub 호출·후보 정확도·fixture 실행은 수행하지 않았다.
