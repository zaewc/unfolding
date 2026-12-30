# 프로젝트 개요·Atlas 읽기 계약

> **[확인]** 2026-12-10 소유자는 프로젝트 표시 이름, 분석 범위, Atlas 노드·관계를 승인된 [학습 경로 v1](learning-paths.md)과 별도 계약으로 정하도록 했다([#54 결정](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999), [#476](https://github.com/zaewc/unfolding/issues/476)).
> **[확인]** 2026-12-12 화면은 프로젝트의 현재 게시본을 한 번에 읽고 같은 게시본의 학습 경로와 결합한다. 이 문서의 HTTP 규칙은 v1로 승인됐다([#476 소유자 결정](https://github.com/zaewc/unfolding/issues/476#issuecomment-7656643800)). 본문의 [확인] 규칙은 이 승인이 근거다.
> **[확인]** 2026-12-12 표시 이름은 GitHub 저장소 `owner/name`이다. 사용자가 저장소를 선택해 프로젝트를 만들 때 저장하고 요청마다 provider에서 읽지 않으며, 저장소 재동기화 때 갱신한다. 사용자가 정하는 이름은 지금은 없다([#476 소유자 결정](https://github.com/zaewc/unfolding/issues/476#issuecomment-7656643800)).
> **[확인]** 2026-12-12 구현 담당: 서버 route와 이름 저장(프로젝트 생성 `POST /projects`, [#286 절](github-projects.md). 결정 원문은 #287로 적었다)은 koreahghg. 2026-12-30 이름 저장 담당은 cfcromn으로 바뀌었다([#54](https://github.com/zaewc/unfolding/issues/54#issuecomment-8210050242), #651). 웹은 서버 route가 병합된 뒤에만 `display_name`의 `null` 처리를 실제 값으로 바꾼다([#476 소유자 결정](https://github.com/zaewc/unfolding/issues/476#issuecomment-7656643800)).

## 요청과 접근 검사

**[확인]** `GET /projects/{project_id}/overview`. 경로 값은 UUID이고 세션 쿠키로 인증한다. 본문·쿼리·Origin은 필요 없다. 별도 endpoint를 두면 접근 상태만 확인하는 #287 호출자가 저장소 유래 텍스트를 받지 않고, 승인된 학습 경로 응답도 그대로 쓸 수 있다.

**[확인]** 2026-12-10 [#287 프로젝트 조회](github-projects.md)는 접근 확인에 필요한 식별자·branch·상태·generation을 반환한다. 저장소 목록 조회의 이름은 그 응답에서만 사용하며 저장하거나 로그에 쓰지 않는다.

**[확인]** 2026-12-12 표시 이름 `display_name`은 프로젝트 생성 때 사용자가 선택한 저장소의 `owner/name`을 Project에 저장한 값이다. 이 저장은 #286 `POST /projects` 생성 경로에 있다(#651). 요청마다 provider에서 읽지 않는다. 응답마다 외부 호출이 생기고 연결이 끊기면 이름도 사라지기 때문이다. 저장소 이름이 바뀌면 저장소 재동기화 때 갱신한다. **[제안]** 2026-12-30 #651: 그 재동기화는 이 route의 접근 검사로 한다. 접근 검사가 이미 GitHub 저장소 목록을 읽으므로 추가 호출이 없고, 저장된 값이 없거나 다를 때만 쓴다. 프로젝트 삭제와 차단 시 다른 파생 데이터처럼 함께 지운다(#101의 5일 기준, #588). 사용자가 정하는 이름은 넣지 않는다([#476 소유자 결정](https://github.com/zaewc/unfolding/issues/476#issuecomment-7656643800)).

**[확인]** 2026-12-13 접근 검사는 학습 경로 읽기와 같은 공유 소유자 검사다. 파생 데이터를 읽는 이 route는 5분 창을 쓰는 `owned_derived_project`(`crates/app/src/projects.rs`, `learning_paths.rs`·`analysis_review.rs`가 사용)를 쓰고, 15분 창인 `owned_project`는 상태 조회 전용이다(#504). 세션 사용자의 소유권과 owner 멤버십으로 Project를 찾고 상태를 판정한 뒤(`access_project`), 트랜잭션을 잡지 않은 채 `verify_repository_within`(`DERIVED_ACCESS_FRESH_SECS`)로 활성 Integration, 차단 여부, 5분 이내 사용자 접근 목록과 현재 설치 저장소 목록 양쪽의 저장소 ID를 확인한다. 이 검사가 모두 끝난 뒤에만 한 트랜잭션에서 검사가 고정한 generation으로 `guard_project` 공유 잠금을 잡고 표시 이름과 해당 Project의 게시 포인터·단계 결과를 읽는다. guard가 읽는 시점에 차단 여부와 generation을 다시 확인하므로 접근 보장은 유지되고, 그 사이 바뀐 Project는 새 상태(403·404·503)로 응답한다. 읽기를 마칠 때까지 잠금을 유지한다. guard 트랜잭션이 연결을 잡은 동안 `verify_repository_within`을 실행하지 않는다. 두 번째 연결을 기다리다 연결 풀이 고갈될 수 있기 때문이다(#490 CodeRabbit 지적).

## 성공 응답과 웹 필드

**[확인]** 2026-12-10 `crates/adapters/src/analysis_snapshots.rs`의 `current`는 게시 포인터에서 snapshot UUID·대상 SHA와 단계별 `stage/schema_version/result`를 읽는다. 자체 트랜잭션과 guard를 쓰며 접근 거부와 미게시가 모두 `None`일 수 있어 이 값만으로 HTTP 상태를 정할 수 없다. 도메인 `analysis/review.rs`의 후보에는 ID·종류·이름·근거 등급·참조 수가 있고, `analysis/interpretation/technology.rs`에는 기술 설명과 입력에서 빠진 파일 목록이 있다. 저장소가 완성된 Atlas나 범위 판정을 제공한다는 보장은 없다.

**[확인]** 200 JSON의 최상위 필드는 모두 필수다. `contract_version`은 정수 1, `generation`은 접근 검사에 고정한 정수다. 나머지 필드와 소비처는 다음과 같다. 기준 타입은 `apps/web/src/_pages/project-overview/model/view.ts`의 `ProjectOverviewView`다.

| 웹 입력 | 응답 필드 또는 담당 계약 | 값과 사용 규칙 |
| --- | --- | --- |
| `project.id` | `project_id` | 요청과 같은 UUID 문자열 |
| `project.name` | `display_name` | GitHub 저장소 `owner/name` 문자열 또는 `null`. 저장된 이름이 없으면 `null`이며 웹은 고정 문구 ‘프로젝트’를 사용한다. 이름은 이 응답의 접근 검사를 통과한 사용자에게만 반환한다 |
| `project.branch` | 범위 밖 · #287의 `branch` | 접근 조회에 이미 있는 값 |
| `project.snapshotId`, `project.targetSha` | `snapshot_id`, `target_sha` | 같은 게시본의 UUID와 40자리 Git SHA 문자열. 미게시 시 둘 다 `null` |
| `coverage` | `coverage` | 게시 결과가 최신 대상보다 뒤처진 것으로 확인되면 `stale`이 우선한다. 대상 범위의 모든 필수 단계가 완료되고 누락 없음이 확인되면 `complete`, 그 밖의 게시본은 `partial`. 미게시는 `null` |
| `nodes[].id`, `.kind` | `nodes[].id`, `.kind` | 게시본 내 고유 문자열. `feature`는 feature ID, `technology`는 기술 키, `module`은 경로의 concept 키 |
| `nodes[].name`, `.summary` | `nodes[].name`, `.summary` | 표시 이름과 한 줄 설명 문자열. 설명이 없으면 빈 문자열. 기능·기술 경로 제목은 같은 종류에서 `paths[].subject == nodes[].id`인 노드의 이름을 쓴다 |
| `nodes[].evidence`, `.references` | `nodes[].evidence`, `.references` | `direct / partial / insufficient` 중 하나와 유효한 근거 참조 수(0 이상 정수). 근거 없는 카탈로그 모듈은 `insufficient`, 0 |
| `edges[].from`, `.to` | `edges[].from`, `.to` | 같은 응답에 있는 출발·도착 노드 ID 문자열 |
| `edges[].relation`, `.verified` | `edges[].relation`, `.verified` | `uses`는 기능→사용 기술, `learns`는 기능·기술→학습 모듈, `prerequisite`는 선수→후속 모듈. 게시 근거가 그 관계 자체를 확인할 때만 boolean `true` |
| `paths`, `completed` | 범위 밖 · #436의 `paths`, `progress.completed_concepts` | 학습 경로 순서와 사용자 진척의 정본은 학습 경로 v1 |

**[확인]** 게시 포인터가 없으면 권한 확인 후 200과 빈 `nodes`·`edges` 배열을 보낸다. 웹은 snapshot이 없는 빈 상태를 표시한다. 게시본이 있으면 단계 결과에서 허용한 필드만 투영한다. 누락된 분석을 추측해 노드·관계를 만들지 않는다. 노드의 근거 등급을 관계 검증으로 간주하지 않는다. 필수 구조 손상·해석할 수 없는 단계 버전은 빈 게시본으로 처리하지 않고 500으로 닫는다.

**[확인]** 웹은 #287의 프로젝트·generation과 두 읽기 응답의 `project_id/generation/snapshot_id/target_sha`를 각 응답에 있는 필드끼리 대조한다. 값이 어긋나면 합치지 않고 새로 조회한다. 같은 게시본에서 경로에 대응하는 노드가 없으면 기존처럼 subject를 표시한다. 기능 ID의 게시본 간 동일성은 #38 범위다.

**[확인]** 2026-12-20 웹 연결(#54): `model/atlas.ts`가 이 응답을 엄격히 읽고(모르는 버전·enum·모양은 unavailable), `model/overview.ts`가 #287의 generation과 두 응답의 generation·`snapshot_id`·`target_sha`를 대조한다. 어긋나면 Project와 두 응답을 한 번 다시 읽고(generation이 바뀌었을 수 있다), 그래도 어긋나면 합치지 않고 error 상태를 보인다. `widgets/knowledge-atlas/model/graph.ts`는 합성 그래프를 쓰는 프로토타입이다. 실제 화면의 근거 enum과 표시 한도는 `view.ts`에 있다. **[확인]** 40/80 등 화면 표시 한도로 응답 그래프를 자르지 않는다.

**[확인]** 2026-12-19 서버 route를 구현했다(`crates/app/src/project_overview.rs`, 읽기는 `adapters::project_overview::read`). 후보와 경로를 `guard_project` 아래 한 트랜잭션에서 읽어 같은 게시본으로 묶는다. 현재 구현의 범위는 다음과 같다. 범위 밖은 그 입력이 저장되기 전에는 값을 만들지 않는 규칙을 따른다.
- 노드: 게시된 후보(기능·기술)와 경로에 나온 모듈. 후보에는 override를 적용하지 않는다(검토 결과는 analysis-review 계약의 몫). 모듈 노드는 `insufficient`·0, 설명은 빈 문자열.
- 관계: `learns`(경로 주제→모듈)와 `prerequisite`뿐이며 모두 `verified: false`다. `uses`는 저장된 근거가 없어 보내지 않는다.
- `coverage`: 게시본이 있으면 `partial`, 없으면 `null`. 최신 대상과의 비교(`stale`)와 `complete` 판정은 단계 완료·누락 기록이 저장된 뒤에 한다.
- `display_name`: 저장된 `owner/name`(`project_display_names`, #651). GitHub 응답에 쓸 수 있는 소유자·이름이 한 번도 없었으면 `null`. 기존 Project는 다음 개요 조회 때 채워진다.
- 노드 ID가 종류 사이에서 겹치면 게시 결과 손상으로 보고 500으로 닫는다.

## 오류와 정보 보호

**[확인]** 모든 성공·실패 응답에 `Cache-Control: no-store`를 붙인다. 실패 시 공통 `ApiError`만 반환한다. 오류 코드와 화면 상태는 [#287](github-projects.md)과 [#404 대응표](learning-paths.md)를 따른다.

| 상태와 코드 | 조건 | 웹 처리 |
| --- | --- | --- |
| 400 `invalid_request` | 잘못된 UUID | not-found |
| 401 `unauthorized` | 세션 없음·무효 | 로그인 |
| 404 `not_found` | 없음·타인 소유·deleted를 같은 본문으로 처리 | not-found |
| 403 `forbidden` | 소유 프로젝트가 suspended·disconnected, 설치·저장소 차단, Integration 비활성, 사용자 접근 만료 또는 양쪽 목록 중 한쪽에 저장소 없음. 저장된 거부 판정은 provider 호출보다 우선 | revoked, 재인증 안내 |
| 503 `deletion_pending` | 소유 프로젝트가 deleting | deleting, 재시도 가능 |
| 503 `provider_unavailable` | GitHub·토큰 provider 장애. rate limit인 경우만 `Retry-After: 60` | unavailable |
| 500 `internal_error` | DB 또는 게시 결과 해석 실패 | unavailable |

**[확인]** 로그에는 request_id, HTTP 상태, 오류 코드만 허용한다. 저장소 유래 이름·레이블·요약·키, 경로, 코드, 토큰, 원본 단계 JSON과 응답 본문은 오류 때도 로그에 남기지 않는다. 웹은 이름과 설명을 신뢰할 수 없는 일반 텍스트로만 렌더링한다. 실제 데이터는 #287 후속과 #99/#101 결정 전까지 사용하지 않고 합성 fixture로 검증한다.

## 버전 관리

**[확인]** 클라이언트는 모르는 추가 필드를 무시한다. 필드 삭제, 타입·의미 변경, enum 값 추가 시 `contract_version`을 올린다. 모르는 버전·enum은 웹에서 unavailable로 처리한다. 첫 비호환 변경 때 URL 분리 여부를 결정한다.
