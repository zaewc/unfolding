# GitHub 연결 계약

> **[확인]** 2026-12-08 #286 `POST /projects`·#287 범위 `GET /projects/{project_id}`를 포함한 #279의 설치·사용자 Integration, #285의 Project 영속화(설치·저장소 차단 반영)와 #280 설치 webhook 수신·live reconciliation, #281 연결 시 사용자 접근 검증, #282 설치 시작·setup·재인증 callback, #284 선택 가능 저장소 목록, #321 차단 기록의 Project 제한, #286 Project 생성 route, #287의 접근 차단 조회 계약(조회 시 현재 접근 재확인과 403/503 보류 포함), #34 사용자 연결 해제와 자격 증명 저장 정책이다. 아래 날짜별 줄(#379·#378·#412)이 이 요약을 확장한다.
> **[확인]** 2026-12-09 #379 Project 캐시 목록(코드 기준)과 요약 캐시의 Project FK cascade(CI 통과)를 기록했다. 세부는 #379 절에 있다.
> **[확인]** 2026-12-10 #378 소유자 결정: 정지·해제 Project는 같은 `POST /projects`로 재활성화(재분석 필요), 삭제 중은 404, 삭제 완료 뒤 새 Project. 구현 세부와 검증 상태는 #378 절에 있다.
> **[확인]** 2026-12-09 #412 worker의 만료·폐기 세션과 연결 state 주기 정리를 기록했다. 세부는 #282 part A 절에 있다.
> **[확인]** 2026-12-24 #608 분석 시작 `POST /projects/{project_id}/analysis`(기본 꺼짐)를 기록했다. 세부는 #608 절에 있다.
> **[확인]** 2026-12-25 #69 분석 상태 `GET /projects/{project_id}/analysis`를 기록했다. 세부는 #69 절에 있다.
> 근거: `crates/domain/src/github_integration.rs`, `crates/adapters/src/github_integrations.rs`,
> `crates/adapters/migrations/20261201154000_create_github_integrations.sql`, `crates/adapters/src/projects.rs`,
> `crates/adapters/migrations/20261201170000_create_projects.sql`, `crates/adapters/src/github_user_access.rs`, `crates/app/src/github_connect.rs`,
> `crates/adapters/src/connection_states.rs`, `crates/adapters/src/github_repositories.rs`, `crates/app/src/github_repositories.rs`,
> `crates/adapters/migrations/20261204140000_add_integration_repository_access.sql`,
> `crates/adapters/src/installation_events.rs`, `crates/adapters/src/installation_reconcile.rs`, `crates/app/src/projects.rs`,
> `crates/adapters/src/github_disconnect.rs`, `crates/app/src/github_disconnect.rs`.
> 범위: Integration·Project 합성 메타데이터 저장소와 기존 `POST /webhooks/github`의 설치 이벤트 수신과 `development_event.process` worker(#280), 연결 시 접근 검증 adapter(#281), 선택 가능 저장소 목록 endpoint(#284), Project 생성(#286)·조회(#287 범위) endpoint.
> HTTP endpoint는 `POST /integrations/github/install`·`GET /integrations/github/setup`·`GET /integrations/github/reauthorize`(#282 절), `GET /integrations/github/{integration_id}/repositories`(#284 절), `POST /projects`(#286 절)·`GET /projects/{project_id}`(#287 절)·`POST /projects/{project_id}/analysis`(#608 절), `POST /integrations/github/disconnect`(#34 절)와 webhook('설치 webhook 수신' 절)이다.

**[확인]** 설치 내부 ID와 Integration ID는 UUID다. 설치 외부 식별자는
`app_id + environment(development/production) + installation_id`로 유일하다.
설치 대상 `account_id`·`account_type(User/Organization)`는 서비스 User가 아니다.
설치에는 저장소 선택 모드(all/selected), Contents·Metadata 읽기 권한 관찰값을 둔다.
Integration은 서비스 `user_id`, 설치 UUID, 안정 숫자 `github_user_id`를 기록한다.
동일 사용자·설치 조합은 유일하며 여러 사용자가 같은 조직 설치를 참조할 수 있다.

**[확인]** 두 레코드의 상태는 pending/active/suspended/disconnected이며 최초 pending이다.
`created_at`과 nullable `verified_at`을 기록하고 active는 검증 시각이 있어야 한다.
설치 active는 두 읽기 권한도 필요하다. 원문 payload·토큰·자격 증명은 저장하지 않는다.

**[확인]** `record_installation`·`record_integration`은 UUID 또는 DB 오류를 반환한다.
중복은 유일성 오류다. `verify_installation`·`verify_integration`은 pending 행을 active로
바꾼 경우 true, 대상 없음·다른 사용자·조건 불충족은 false, DB 실패는 오류다.
#284부터 `verify_integration`은 active 행도 다시 검증해 `verified_at`과 사용자 접근 저장소 ID를 갱신하고 true를 반환한다 이때 차단 조건은 설치 차단(repository_id=0)만 본다.
`verify_integration`은 재인증 만료 시각도 받아 같은 UPDATE 조건(`만료 > clock_timestamp()`, DB 시계)으로
검사하므로 만료 뒤에는 활성화가 저장되지 않고 false다. 이 조건은 행 잠금 대기 뒤에 읽는 `clock_timestamp()`로 평가한다.
같은 App·환경·설치에 차단이 하나라도 있으면 `verified_installation`과 같은 조건으로 활성화하지 않는다. 활성화 완료 후의 만료는 영향이 없다.
검증 함수는 독립적인 GitHub 검증을 끝낸 내부 호출자용이다. `verify_integration`의 호출자는 #281 Verifier뿐이고 `verify_installation`은 #282 part B가 서명된 webhook 관찰값으로 만든 설치에만 호출한다.
`verified_installation(user_id, integration_id)`은 양쪽 active·검증 시각·필수 읽기 권한을
만족할 때만 설치 UUID를 반환하고 나머지는 None, DB 실패는 오류다.
이 값은 권한 증명이 아니며 실제 사용에는 현재 GitHub 접근과 ProjectMember 검사가 필요하다.

~~**[미결정]** #31의 메타데이터 보관·연결 해제 후 삭제 및 실데이터 허용 범위는 소유자 결정 전이다.~~
(2026-12-01 #31 소유자 답변으로 대체됨. 아래 #285 절 참고.)
합성 fixture만 사용한다. 사용자 삭제 시 해당 Integration은 cascade 삭제되며 공유 설치는 남는다.
callback·HTTP 계약은 아래 #282 절이다. 연결 시 접근 검증은 아래 #281 절, live reconciliation은 #280 part B 절이 다룬다.

## Project와 소유자 멤버십 (#285)

**[확인]** 2026-12-01 근거: `crates/adapters/src/projects.rs`,
`crates/adapters/migrations/20261201170000_create_projects.sql`, `crates/adapters/tests/projects.rs`.
Project는 UUID·owner·Integration·안정 숫자 repository_id·selected_branch·generation을 기록한다.
Integration의 사용자와 owner는 복합 FK로 같아야 하고 ProjectMember는 해당 owner 한 명만 허용한다.
`create_project`는 active·검증 시각·필수 읽기 권한을 갖춘 설치/Integration을 잠근 뒤
Project와 owner 멤버십을 한 트랜잭션으로 생성한다. 성공은 Some(UUID), 사용할 연결 없음은 None,
중복·DB 실패는 sqlx 오류다. 현재 GitHub 저장소 접근은 호출자가 별도로 검증해야 한다.

**[제안]** 유일성은 `owner_id + repository_id + selected_branch`로 정한다(#285 제안).
설치가 달라도 같은 조합은 동시 생성 중 하나만 성공하며 다른 owner/branch는 별개다.
~~deleted tombstone도 이 키를 예약한다. 재연결·키 재사용 정책은 별도 결정이 필요하다.~~
#378 소유자 결정으로 deleted tombstone은 더 이상 키를 예약하지 않고 정지·해제 Project는 같은 키로 재활성화한다(#378 절).

**[확인]** `read_project(owner_id, id)`는 owner 멤버십과 양쪽 연결 상태를 검사하며
active Project만 Some(Project), 다른 사용자·차단·대상 없음은 None, DB 실패는 오류다.
연결 상태는 분석 진행과 독립된 active/suspended/disconnected/deleting/deleted다.
`transition_connection`은 owner 멤버십·예상 generation과 허용 전이를 검사하고 성공 시 generation을
1 증가시켜 true, 불일치는 false를 반환한다. active→suspended/disconnected/deleting,
suspended→active/disconnected/deleting, disconnected→active(#378 추가)/deleting, deleting→deleted만 허용한다.
재활성화 전 현재 접근 확인은 호출자 책임이다. deleted는 되살리지 않는다.
기존 jobs.project_id에 값이 있으면 마이그레이션은 명시적 owner 매핑을 요구하며 실패한다.
빈/NULL 참조는 유지하고 새 FK는 이후 고아 참조를 거부한다(자동 삭제·임의 매핑 없음).

**[확인]** 2026-12-02 근거: `crates/adapters/src/projects.rs`, `crates/adapters/tests/projects.rs`(로컬 Postgres 통과).
같은 App·환경·설치에 설치 차단(repository_id=0) 또는 Project의 repository_id 차단이 있으면
`read_project`는 None, `create_project`는 None을 반환하고 `transition_connection`의 active 복귀는 false다. (#321: active 복귀는 Integration·설치의 active·verified와 읽기 권한도 요구한다.)
다른 저장소 차단은 이 Project를 숨기지 않는다. 해제·삭제 즉시 접근 차단(#31 소유자 답변, #101)에 따라
연결 상태를 바꾸지 않고 차단 기록만으로 즉시 막는다.

**[확인]** 2026-12-01 #31 소유자 답변으로 위 #279 당시 보관 미결정은 갱신됐다.
repo/설치/Project 메타데이터도 해제·삭제 즉시 접근 차단, 주 데이터 5일 이내 삭제 목표다(#101, 2026-12-21 #588로 7일에서 줄임).
게이트 전 합성/공개 저장소만 허용하며 실제 비공개 메타데이터도 제외한다.
HTTP·ApiError·분석 시작·회수 이벤트 처리·물리 삭제 실행은 이 슬라이스에 없다(#286/#287 후속).

**[확인]** 2026-12-07 #321 근거: `crates/adapters/src/projects.rs`(`fence_denials`, `guard_project`), `crates/adapters/tests/projects.rs`
(`cargo test -p unfolding-adapters --test projects`, 로컬 Postgres 18, 작성자 실행 통과). 근거 파일에 `installation_events.rs`·`installation_reconcile.rs`(차단 기록과 같은 트랜잭션에서 `fence_denials` 호출)를 포함한다.
차단 기록(webhook 수신·live reconciliation)과 같은 트랜잭션에서 기존 Project를 제한한다. 설치 전체 차단(repository 0)은 active Project를
`suspended`로, 저장소 차단은 그 저장소의 active·suspended Project를 `disconnected`로 바꾸고 generation을 올린다. 제한된 Project의
queued job은 `cancelled`, running job은 `cancel_requested`가 된다. 다른 설치·저장소의 Project, `disconnected`·`deleting`·`deleted` 상태는
건드리지 않으며 반복·역순 데이터는 더 바꾸지 않는다. 차단 행을 지워도 Project는 되살아나지 않는다.
`transition_connection`의 active 복귀는 차단 없음에 더해 Integration·설치가 active이고 verified이며 읽기 권한을 가질 때만 된다.
`guard_project`는 호출자 트랜잭션에서 Project 행에 공유 잠금을 잡고 소유자·멤버십·generation·active 상태·저장된 접근 상태를 확인한다.
저장된 메타데이터는 현재 GitHub 권한이 아니다. 독립적인 사용자 접근 검증, 공개 route, 정리 엔진은 #287 후속이다.
**[추론]** 2026-12-10 #377: `analysis_initial` job은 토큰 발급·소스 가져오기 전과 게시 트랜잭션 안에서 `guard_project`와 job lease(fence·`cancel_requested`)를 같은 판단으로 확인한다(`analysis_snapshots::fence`·`publish`). 차단되었거나 generation이 바뀌었으면 `project_fenced`, lease를 잃었거나 취소되었으면 `stale_job`으로 멈추고 게시하지 않으며 오류에는 프로젝트 내용을 넣지 않는다. 근거: `crates/app/tests/analysis_initial.rs`(fetch 전 차단·취소, fetch 도중 차단 경쟁). 로컬 실행은 못 했고 CI가 검증한다. **[제안]** 다른 job 종류의 쓰기 경로는 해당 job을 추가하는 PR에서 같은 함수를 쓴다.

## 설치 webhook 수신 — #280 part A

**[확인]** 2026-12-01 근거: `crates/app/src/webhook.rs`, `crates/adapters/src/installation_events.rs`,
`crates/app/tests/webhook.rs`. 기존 `POST /webhooks/github`는 원문 HMAC-SHA-256
`X-Hub-Signature-256`, 1–128 ASCII graphic 문자 `X-GitHub-Delivery`,
1–64 영숫자/밑줄 `X-GitHub-Event`와 JSON을 요구한다. 새 전달은 빈 202,
중복·ping은 빈 200이다. 잘못된 입력은 invalid_request/400, 서명은 unauthorized/401,
DB 실패는 internal_error/500이다. 본문 1 MiB 초과는 413이며 ApiError 본문이 아니다
(`crates/app/tests/webhook.rs`의 본문 크기 테스트로 확인).

**[확인]** `UNFOLDING_GITHUB_APP_ID`(양의 i64)와 `UNFOLDING_GITHUB_ENVIRONMENT`
(development/production)를 함께 설정해야 설치 이벤트를 받는다. 미설정 시 설치 입력은 400,
부분/잘못된 설정은 기동 오류다. push 처리는 그대로다. installation은 created/suspend/unsuspend/
deleted/new_permissions_accepted, installation_repositories는 added/removed만 허용한다.
설치·App·계정·저장소 ID는 양의 i64, 계정은 User/Organization, 선택은 all/selected다.
Contents·Metadata는 미지정/none/read/write만 허용하며 읽기 가능 여부만 저장한다.
repositories/repositories_added/repositories_removed는 각각 최대 1000개이며 후자 이벤트는 added/removed 배열 모두 필수다.

**[확인]** 전달·정규화 관찰값·차단·delivery_id만 담은 작업을 한 트랜잭션으로 등록한다.
정규화 값은 action·계정 ID/type·선택 모드·읽기 권한·저장소 ID 배열뿐이다. 원문·이름·토큰은 저장하지 않는다.
suspend/deleted는 설치 차단(repository_id=0), removed는 저장소별 차단을 즉시 영속화한다.
차단은 callback보다 먼저 와도 유지되며 현재 검증 참조/설치 활성화는 해당 App·환경·설치에
차단이 하나라도 있으면 보수적으로 설치 전체를 거부한다. 중복은 관찰/차단을 변경하지 않고 작업만 복구한다.
늦은 added/unsuspend는 차단을 지우거나 접근을 허용하지 않는다.

~~**[미결정]** live reconciliation·fence 검증 worker 등록·차단 해제는 별도 PR에서 구현한다.~~
(#280 part B로 대체됨. 아래 절 참고.)
실제 비공개 메타데이터는 #31 소유자 답변과 #99/#101 게이트에 따라 계속 금지한다.

## 설치 live reconciliation — #280 part B

**[확인]** 2026-12-02 근거: `crates/adapters/src/installation_reconcile.rs`,
`crates/adapters/tests/installation_reconcile.rs`, `crates/app/src/main.rs`.
worker는 `UNFOLDING_GITHUB_APP_ID`·`UNFOLDING_GITHUB_ENVIRONMENT`·`UNFOLDING_GITHUB_APP_PRIVATE_KEY_PATH`가
모두 있을 때만 `development_event.process`를 등록한다. 없으면 작업은 대기열에 남는다.
작업은 delivery_id로 정규화 관찰값의 App·환경·설치만 읽고, 설정 범위와 다르거나 관찰값이 없으면
재시도 없이 실패한다. 웹훅 본문은 다시 읽지 않는다.

**[확인]** 코드의 live 판정 매핑: 설치 토큰 provider가 Forbidden/InstallationNotFound/InvalidRequest
(`github_installation_token.rs`의 403/404/400·422 매핑)를 돌려주거나 `GET /installation/repositories`가
rate limit 표시 없는 403/404를 돌려주면 거부다. 거부는 설치 차단(repository_id=0)을 추가한다.
401·rate limit 표시가 있는 403·그 밖의 상태·네트워크 오류는 재시도하며 아무것도 바꾸지 않는다.
#284부터 토큰 발급의 429와 rate limit 표시가 있는 403은 `TokenError::RateLimited`(`token_rate_limited`)이며 거부가 아니라 재시도다.
코드 상한은 요청당 100개, 최대 10쪽이며 넘으면 재시도 없이 실패하고 차단은 그대로다.
활성이면 같은 App·환경·설치의 설치 차단과 현재 목록에 있는 저장소의 차단만 지운다.
설치 행의 status·권한 열은 바꾸지 않는다(#287 범위).
**[추론]** 이 상태 코드가 GitHub의 정지·삭제·권한 부족을 뜻한다는 해석은 GitHub 문서로 다시 확인하지 않았다.
어긋나도 거부 쪽으로만 틀리거나 재시도하므로 접근을 넓히지 않는다.

**[확인]** 2026-12-02 수렴(`installation_reconcile.rs` 테스트
`live_state_clears_only_the_event_scope_and_never_undoes_newer_denials`,
`stale_fences_and_provider_failures_publish_nothing`, 로컬 Postgres 통과): 같은 설치는 트랜잭션 advisory lock으로 live 확인과 반영을 직렬화한다.
반영 전에 같은 트랜잭션에서 job fence·running·미취소를 `FOR UPDATE`로 확인하며 낡은 fence는 아무것도 쓰지 않는다.
live 확인 전에 같은 설치의 설치 이벤트 수(삭제되지 않아 단조 증가)를 세고, 차단 해제 DELETE는 같은
스냅샷에서 그 수가 그대로일 때만 지운다. 확인 중 커밋된 이벤트와 그 차단은 남고, 그 이벤트의 작업이 다시 확인한다. 따라서 중복·재시도·순서 뒤바뀜·callback 선행·
삭제 뒤 늦은 added가 오래된 접근을 다시 열지 않는다. 테스트는 합성 토큰 포트와 로컬 HTTP fixture만 쓴다.

**[추론]** GitHub가 이미 폐기한 캐시 토큰은 401이 되어 재시도 후 실패로 끝날 수 있다. 접근을 열지는 않는다.
토큰 캐시 무효화가 필요하면 후속 이슈로 다룬다.

## #281 연결 시 사용자 접근 검증

**[확인]** 2026-12-01 `github_user_access::Verifier::verify`는 서비스 사용자 UUID와
Integration UUID, 짧은 재인증의 `Authorization`을 받는다. 저장소에서 사용자 소유권,
로그인 GitHub 숫자 ID와 Integration의 일치, active 설치와 필수 읽기 권한, 설치 차단 없음을 확인한다.
차단이 있으면 provider 호출 없이 `Forbidden`이다. #284부터 이미 active인 링크의 재검증은 설치 차단(repository_id=0)만 막고 저장소별 차단은 무시한다(목록이 해당 저장소를 뺀다). pending 링크 활성화는 기존대로 차단 하나라도 있으면 막는다.
`GET /user`의 ID가 일치하고 `GET /user/installations`에 같은 App·설치 ID가 있으며
중지 상태가 아닐 때만 `GET /user/installations/{installation_id}/repositories`를 조회한다.
설치 항목에 `suspended_at` 필드가 없으면 잘못된 응답(`ProviderUnavailable`)이고 명시적 null만 중지 아님이다.
조직 account ID를 개인 GitHub ID와 비교하지 않는다. 근거: adapter와 합성 provider 테스트,
[GitHub 사용자 API](https://docs.github.com/en/rest/users/users#get-the-authenticated-user),
[설치 API](https://docs.github.com/en/rest/apps/installations?apiVersion=2022-11-28).

**[확인]** 2026-12-01 두 목록은 페이지당 100개, 각각 최대 10페이지다. 짧은 마지막
페이지까지 읽고 상한 도달·잘못된 응답·실패 시 부분 결과를 반환하지 않는다. provider가
반환한 URL은 따라가지 않는다. 성공 시 해당 Integration만 #279 저장소로 검증하고
사용자에게 접근 가능한 저장소 숫자 ID 목록(중복 제거)과 `verified_at`을 반환한다.
설치 토큰의 저장소 목록은 사용자 권한 증거가 아니다. 이후 접근의 권한 보장은 아니다.
상한은 이 adapter의 설계 값이다. 근거: `crates/adapters/src/github_user_access.rs`와 합성 provider 테스트.

**[확인]** 2026-12-01 [#31 소유자 답변](https://github.com/zaewc/unfolding/issues/31#issuecomment-7306057708)에
따라 로그인 전용 user authorization을 연결 시 짧은 재인증까지 확장했다. 토큰은 메모리에서만
소유하고 검사 후 버리며 #199/#34의 암호화 저장도 사용하지 않는다. 만료는 provider 만료와
생성 후 5분 중 빠른 시각이고 요청마다 검사한다(요청당 최대 10초). 만료·401·폐기 시 재인증이
필요하다. 최종 활성화 쓰기도 같은 만료 시각을 조건으로 하며 그 사이 만료되면 `Forbidden`이다. 자동 갱신·정기 재확인·제품 route 연결은 이번 범위 밖이며 secure callback이 후속이다.
5분·10초 값은 이 adapter의 설계 값이다. 근거: `Authorization::new`와 `Verifier::get`.

**[제안]** 향후 HTTP 매핑: `InvalidRequest`→invalid_request/400,
`Unauthorized`→unauthorized/401, `Forbidden`→forbidden/403,
`ProviderUnavailable`(네트워크·잘못된 응답·페이지 상한·429·rate-limit 403·5xx)→provider_unavailable/503.
DB 오류 `Store`는 내부 오류로 처리한다. 현재 endpoint·ApiError 변경은 없다.

## #282 part A 설치 시작과 setup callback

**[확인]** 2026-12-03 근거: `crates/app/src/github_connect.rs`, `crates/adapters/src/connection_states.rs`,
`crates/adapters/migrations/20261203120000_create_github_connection_states.sql`, `crates/app/tests/github_connect.rs`(로컬 Postgres 통과).
`UNFOLDING_GITHUB_APP_SLUG`(개발 `unfolding-dev`, 영숫자·`-`만)와 GitHub 로그인 설정이 있을 때만 두 route를 연다.

**[확인]** 연결 state는 32바이트 난수(base64url 43자)이고 SHA-256만 저장한다. 목적(install/reauthorize)·서비스 사용자·세션에
묶이며 DB 시계로 10분 뒤 만료된다. 같은 사용자·같은 세션·같은 목적의 미사용·미만료 state만 한 번 소비한다.
틀린 값·다른 세션·다른 사용자·만료·재사용은 행을 바꾸지 않고 거부한다. 세션이 폐기됐거나 절대 만료를 넘었거나 사용자 삭제가 시작되면 발급(install은 401, reauthorize 단계는 `invalid`)과 소비 모두 거부한다. 유휴 만료는 호출 직전 `sessions::validate`가 확인한다. 만료·소비된 행은 `connection_states::purge_dead`로 지운다. **[확인]** 2026-12-09 #412 worker 프로세스가 `crates/app/src/purge.rs`로 `sessions::purge_dead`를 먼저, 이어서 `connection_states::purge_dead`를 시작 직후와 `UNFOLDING_PURGE_INTERVAL_SECS`(기본 3600, 1~86400)마다 실행한다. **[추론]** 둘 다 단일 `DELETE`(`connection_states::purge_dead`, `sessions::purge_dead`)라 replica가 여럿이어도 무해하다. 실패는 안정 코드 `purge_failed`만 로그에 남기고 다음 주기에 다시 하며 worker는 계속 돈다. 로그에는 정리 이름과 삭제 행 수만 있고 state 값·세션 ID·사용자 ID는 없다. 근거: `crates/app/src/purge.rs`, `crates/app/src/main.rs`(worker가 시작·종료 시 대기), `crates/app/src/config.rs`, `crates/app/tests/purge.rs`. state는 CSRF·상관관계 용도이며 권한이 아니다.
웹(#313)이 서버 액션에서 install을 호출하므로 브라우저 쿠키가 아닌 서버 저장 state를 쓴다.

**[확인]** `POST /integrations/github/install`: `Origin`이 웹 origin과 다르거나 없으면 forbidden/403,
세션 없음·무효는 unauthorized/401, 저장 실패는 internal_error/500(JSON ApiError).
성공은 303과 `Location: https://github.com/apps/<slug>/installations/new?state=<state>`, `Cache-Control: no-store`다.
요청 본문·return path는 받지 않는다. 결과 이동 위치는 아래 고정 경로뿐이라 외부로 보낼 수 없다.

**[확인]** `GET /integrations/github/setup`(`state`, `installation_id`, `setup_action`)은 브라우저용이라 JSON 오류 없이 항상 303이다.
결과는 `<웹 origin>/connect/github?result=<code>`이고 #313 웹 코드와 같다. 세션 없음·state 없음(GitHub에서 직접 설치)·
틀림·만료·재사용·다른 세션·잘못된 query는 `invalid`이며 우리 화면에서 다시 시작해야 한다.
**[추론]** 아래 `setup_action` 매핑은 코드(`github_connect.rs`)와 그 테스트로 확인했지만 GitHub 값 자체는 문서로 확인하지 못했다. 유효 state 뒤 `setup_action=request`는 `pending`(조직 승인 대기), 설치 ID 없음은 `cancelled`, 그 밖의 action은 `invalid`,
저장 실패는 `app-unavailable`이다. install/update와 양의 설치 ID면 install state를 소비하고 그 설치 ID를 담은
reauthorize state를 새로 발급해 GitHub 사용자 인가 URL(`UNFOLDING_GITHUB_REAUTHORIZE_URI`)로 보낸다.
**[확인]** 이 route는 Integration을 만들거나 활성화하지 않는다. 설치 ID는 검증 전 힌트다. 요청 로그는 route만 남기고 query는 남기지 않는다.

**[확인]** GitHub setup URL 문서는 `installation_id`가 위조될 수 있으니 사용자 토큰으로 사용자와 설치의 연관을 확인하라고 한다
([About the setup URL](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/about-the-setup-url), 2026-12-03 확인).
**[추론]** 설치 링크의 `state`가 setup URL redirect에 그대로 돌아온다는 점은 [공유 문서](https://docs.github.com/en/apps/sharing-github-apps/sharing-your-github-app)가
"설치 후 상태로 돌려보낸다"고만 적어 명시 확인하지 못했다. `setup_action` 값도 문서로 확인하지 못했다. 돌아오지 않으면 `invalid`로 닫히며 접근을 열지 않는다.
part B 로컬 QA에서 `unfolding-dev`로 확인한다. setup URL 값 자체는 배포 도메인이 정해지면 소유자가 알린다(#31).

## #282 part B 재인증 callback과 Integration 결합

**[확인]** 2026-12-04 근거: `crates/app/src/github_connect.rs`, `crates/adapters/src/github_integrations.rs`,
`crates/app/tests/github_connect.rs`(`cargo test -p unfolding-app --test github_connect`, 로컬 Postgres·합성 GitHub fixture, 작성자 로컬 실행 2026-12-04 통과). 두 route와 함께 열리며
webhook 범위(`UNFOLDING_GITHUB_APP_ID`·`UNFOLDING_GITHUB_ENVIRONMENT`)도 있어야 세 route를 모두 연다.

**[확인]** `GET /integrations/github/reauthorize`(`state`, `code`, `error`)는 항상 `<웹 origin>/connect/github?result=`로 303이다.
같은 사용자·세션의 reauthorize state를 먼저 소비한다. 세션·state 문제는 `invalid`, state가 맞은 뒤 `error=access_denied`는
`cancelled`, 그 밖의 error·code 거부는 `invalid`다. code는 `UNFOLDING_GITHUB_REAUTHORIZE_URI`를 redirect_uri로 교환한다.
사용자 토큰은 메모리에서만 쓰고 저장·로그하지 않는다. 만료는 코드상 #281 `Authorization::new`의 5분 상한이며 GitHub가 준 만료값은 읽지 않는다(설계 값).

**[확인]** 설치 행이 없으면 같은 App·환경·설치의 가장 최근 webhook 관찰값(#280, HMAC 검증)으로 pending 행을 만들고
`verify_installation`으로 활성화한다(필수 읽기 권한·차단 없음 조건). 기존 행은 최신 관찰값의 두 읽기 권한만 갱신하므로 나중에 권한을 허용하면 연결할 수 있다. 상태는 여기서 낮추지 않는다. active 행에서 권한이 줄어든 관찰값은 반영하지 않고 #287이 처리할 때까지 active로 남는다. 그동안에도 GitHub가 설치 토큰의 읽기를 거부하므로 저장소 내용을 읽을 수 없다(#279 CHECK 제약상 active 행은 두 읽기 권한이 필요하다). 관찰값이 없으면
(callback이 webhook보다 먼저) 아무것도 만들지 않고 결과 코드 `syncing`이다(#552, 2026-12-17부터. 이전에는 `pending`이었고 `pending`은 이제 조직 관리자 승인 대기 `setup_action=request`만이다).
그다음 로그인 GitHub ID로 pending Integration을 만들거나 기존 것을 재사용하고 #281 Verifier로 활성화한다.
성공은 `connected&integration=<uuid>`다. #284부터 이미 active인 같은 사용자의 Integration도 Verifier로 다시 검증해 접근 스냅샷을 갱신한다(실패하면 위 매핑, 상태는 낮추지 않음).
Verifier의 `InvalidRequest`·`Unauthorized`·`Forbidden`(위조 설치 ID, 다른 사용자, 중지, 차단)은 `invalid`,
`ProviderUnavailable`·`Store`·저장 실패는 `app-unavailable`이다. 쿼리의 설치 ID를 그대로 결합하지 않는다.

**[추론]** 웹(#313)에는 '권한 없음' 전용 결과 코드가 없어 접근 거부도 `invalid`(처음부터 다시 연결)로 보낸다.
전용 문구가 필요하면 웹·계약을 함께 바꾼다.

**[미결정]** `unfolding-dev`로 수동 QA가 남았다. setup redirect에 `state`·`setup_action`이 실제로 돌아오는지(위 [추론]),
App에 setup URL과 재인증 callback URL 등록, 개인·조직 설치와 조직 승인 대기 흐름을 확인해야 한다.
만료·소비된 state 행 정리는 아직 없다(행이 작고 사용자 삭제 시 cascade). 필요해지면 worker sweeper에 붙인다.


## #284 선택 가능 저장소 목록

**[확인]** 2026-12-04 근거: `crates/adapters/src/github_repositories.rs`, `crates/app/src/github_repositories.rs`,
`crates/adapters/migrations/20261204140000_add_integration_repository_access.sql`, `crates/app/tests/github_repositories.rs`
(`cargo test -p unfolding-app --test github_repositories`, 로컬 Postgres·합성 토큰 포트·로컬 HTTP fixture, 작성자 로컬 실행 2026-12-04 통과).
GitHub 로그인과 App 자격 증명(`UNFOLDING_GITHUB_APP_ID`·`UNFOLDING_GITHUB_APP_PRIVATE_KEY_PATH`)이 모두 있을 때만 route를 연다.
설치 토큰은 #203 `GithubAppTokenProvider`(캐시 포함)로 받고 저장하지 않는다.

**[확인]** 사용자 접근: 사용자 토큰을 저장하지 않으므로(#31 소유자 답변) #281 Verifier가 연결 시 얻은 사용자 접근 저장소
숫자 ID(정렬·중복 제거)를 `verify_integration`과 같은 UPDATE로 `github_integrations.accessible_repository_ids`에 기록한다.
이름은 저장하지 않고 Integration 행과 함께 삭제된다. 목록은 설치 토큰의 `GET /installation/repositories` 한 쪽(100개)과 이 ID 집합의 교집합에서
같은 App·환경·설치의 저장소 차단을 뺀 결과다. 설치에만 있는 저장소는 보이지 않는다. 이 목록 응답의 저장소 이름은 응답에만 쓰고 저장·로그하지 않는다.
**[제안]** 이 ID 집합 보관은 #31 답변의 "필요한 메타데이터만, #101 삭제 기준"에 맞춘 해석이다. 숫자 ID만 저장하는 연결 시점 스냅샷이며
#281 Verifier의 검증(최초 활성화 또는 active 링크의 재연결)에서만 갱신된다. 목록은 매번 현재 설치 접근(설치 토큰 목록)과 교집합하고 차단을 적용하므로
스냅샷만으로 접근이 넓어지지 않는다. #101 삭제 기준을 따른다: 해제·삭제가 시작돼 Integration이 active가 아니면 즉시 403으로 쓰지 않고,
값은 Integration 행과 함께 지워진다(사용자 삭제 cascade, 해제·정지 처리는 #287 후속).
**[미결정]** #31 소유자 답변은 법률 검토 전 잠정 기준이므로 검토 결과가 다르면 이 보관을 다시 정한다.

**[확인]** `GET /integrations/github/{integration_id}/repositories?cursor=<1–10>`(세션 쿠키). 200은
`{"repositories":[{"id","name","private","default_branch"}],"next_cursor","complete","stale"}`이고 `Cache-Control: no-store`다.
`cursor`는 GitHub 쪽 번호 문자열이며 없으면 1이다. `next_cursor`는 쪽이 가득 찼고 10쪽 미만일 때만 다음 번호, 아니면 null이다.
`complete`는 마지막 쪽(100개 미만)일 때만 true다. 10쪽이 가득 차 상한에 닿으면 null·false다.
교집합으로 쪽이 비어도 `next_cursor`가 있으면 다음 쪽을 읽어야 한다. 마지막 사용자 검증이 15분보다 오래됐거나 접근 ID 집합이 없으면(#284 전에 검증됨) provider 호출 전에 forbidden/403으로 막고 저장소 이름을 내지 않는다(fail-closed).
웹은 이 403을 받으면 설치 흐름(`POST /integrations/github/install`)부터 다시 연결해 재인증해야 하며, 재연결은 active 링크도 다시 검증한다.
`stale`은 #314 웹 응답 형태를 지키려고 남긴 필드이며 오래된 접근은 200에 이르지 않으므로 항상 false다.
**[제안]** 15분(`ACCESS_FRESH_SECS`)·10쪽(`MAX_PAGE`)은 이 adapter의 설계 값이다. 선택이 15분보다 오래 걸리면 재인증이 필요하다.

**[확인]** ApiError: 잘못된 Integration ID·cursor는 invalid_request/400, 세션 없음은 unauthorized/401,
다른 사용자 또는 없는 Integration은 같은 본문의 not_found/404(사용자 간 공개 정책 동일), 자기 Integration이 active가 아니거나
설치 차단·정지·회수(토큰 provider의 Forbidden/InstallationNotFound/InvalidRequest, 목록의 rate limit 표시 없는 403/404), 15분이 지난 사용자 검증은 forbidden/403(모두 재연결로 해결),
토큰 provider의 그 밖의 오류·401·5xx·잘못된 응답은 provider_unavailable/503, GitHub rate limit(토큰 발급 또는 목록 요청의 429, `retry-after`/`x-ratelimit-remaining: 0`이 있는 403)은
`Retry-After: 60`이 붙은 provider_unavailable/503이다. budget_exceeded로 매핑하지 않는다. DB 실패는 internal_error/500이다.
**[확인]** 2026-12-04 `apps/web/src/shared/api/projects.ts`(#314)의 `listRepositories`가 쓰는 경로·`cursor` query·필드명(`repositories[].id/name/private/default_branch`, `next_cursor`, `complete`, `stale`)과 일치한다.
**[확인]** 2026-12-15 #289: 웹은 403(재인증 안내), 404(찾을 수 없음), `Retry-After`가 붙은 503(잠시 뒤 재시도)을 서로 다른 상태로 보인다(`apps/web/src/shared/api/projects.ts`, 단위 테스트로만 확인했고 브라우저 관찰은 없다).

## #286 Project 생성

**[확인]** 2026-12-08 근거: `crates/app/src/projects.rs`, `crates/adapters/src/projects.rs`(`ensure_project`),
`crates/adapters/src/github_repositories.rs`(`Lister::verify_selection`), `crates/app/tests/projects.rs`
(`cargo test -p unfolding-app --test projects`, 로컬 Postgres·합성 토큰 포트·로컬 HTTP fixture, 작성자 로컬 실행 2026-12-08 통과).
저장소 목록과 같은 조건(GitHub 로그인 + App 자격 증명)일 때만 route를 연다. Project 조회는 아래 #287 절이다.

**[확인]** `POST /projects` JSON `{"integration_id": UUID, "repository_id": 양의 정수, "branch": 문자열}`.
알 수 없는 필드는 거부하고 본문은 4 KiB까지다. `Origin`이 웹 origin과 다르거나 없으면 forbidden/403, 세션 없음·무효는 unauthorized/401,
잘못된 JSON·UUID·ID·branch는 invalid_request/400이며 이 순서로 검사한다. branch는 1~255바이트, 제어 문자·앞뒤 공백·빈 `/` 구간·`.`/`..` 구간이 없어야 한다([제안] 설계 한도, 존재 여부는 GitHub가 정한다).
성공은 `{"project_id","repository_id","branch","connection_state","generation"}`와 `Cache-Control: no-store`다. 새 Project는 201이고 `connection_state=active`, `generation=1`이다.
대상 SHA·저장소 이름·토큰·내용은 응답과 로그에 없다. 재검증 때 GitHub에서 읽은 `owner/name`은 `project_display_names`에 저장하고 [개요 응답](project-overview.md)에서만 보낸다(#651). 생성은 소스를 가져오지 않고 AI를 부르지 않으며 분석 성공을 뜻하지 않는다.
Project의 대상 SHA는 저장하지 않으며(컬럼 없음) 분석이 고정할 때까지 없는 것으로 본다. #45는 이 응답을 '분석 전 Project'로 받는다.

**[확인]** 서버 재검증: 클라이언트 값은 신뢰하지 않고 `Lister::verify_selection`이 #284와 같은 검사(소유 Integration·활성·15분 이내 사용자 접근 스냅샷·설치 토큰·설치 저장소 목록과 사용자 접근 ID의 교집합·차단)로
저장소가 지금 선택 가능한지 최대 10쪽까지 확인하고, 설치 토큰으로 `GET /repositories/{repository_id}/branches/{branch}`를 호출해 branch 존재와 이름 일치를 확인한다([추론] 이 branch 경로 형태는 로컬 fixture로만 확인했고 GitHub 문서로 확인하지 못했다).
그 뒤 한 트랜잭션에서 Integration·설치 상태와 차단을 `FOR SHARE`로 다시 확인하고 Project와 owner 멤버십을 함께 만든다(`ensure_project`). 따라서 목록 이후 바뀐 접근은 만들지 못한다.
100개 쪽 10개 안에 없는 저장소는 선택할 수 없다(#284와 같은 한도).

**[제안]** 중복 규칙(이슈 #286은 '정책 승인 후'라고 하며 승인 기록이 아직 없다): 같은 소유자·저장소·branch 중복은 새로 만들지 않는다.
같은 Integration의 active Project가 이미 있으면 200으로 그 Project를 돌려주고(멱등), 새로 만들면 201이다. 동시에 같은 요청이 여러 번 와도 `ON CONFLICT DO NOTHING`이 유일 키에서 직렬화해
정확히 하나가 201이고 나머지는 같은 Project를 200으로 받는다(유일성 오류가 응답으로 나가지 않는다). 충돌 코드(409)는 만들지 않는다(이슈 문구). 이 규칙은 승인 전 제안이며 승인 결과가 다르면 `ensure_project`의 이 분기만 바꾼다.
같은 소유자·저장소·branch의 Project가 다른 Integration의 것이거나 삭제 중(`deleting`)이면 새로 만들지도 돌려주지도 않고 not_found/404다(구분 불가).
~~이 상태의 재활성화 경로는 #287 후속이다([미결정]).~~ 정지·해제 Project는 아래 #378 절대로 재활성화한다.

## #378 정지·해제 Project 재활성화

**[확인]** 2026-12-10 소유자 결정(zaewc, #378 댓글): 같은 소유자가 같은 저장소·branch로 `POST /projects`를 다시 하면 `suspended`·`disconnected` Project는 새로 만들지 않고 기존 Project를 재활성화한다.
조건은 유효하게 검증된 Integration·설치와 현재 사용자의 저장소 접근 확인이며, 상태 전이는 `transition_connection` 규칙을 쓴다. `deleting`은 되살리지 않고 계속 404, 삭제가 끝난(`deleted`) 뒤에는 새 Project로 만든다.
다른 사용자·다른 Integration의 Project는 지금처럼 같은 404다. 차단 뒤 파생 데이터가 지워졌을 수 있으므로 재활성화한 Project는 재분석이 필요하다.

**[추론]** 2026-12-10 구현 근거: `crates/adapters/src/projects.rs`(`ensure_project`, `transition_connection`), `crates/app/src/projects.rs`,
`crates/adapters/migrations/20261210120000_release_deleted_project_keys.sql`, `crates/adapters/tests/projects.rs`, `crates/app/tests/projects.rs`.
작성자 환경에 Postgres가 없어 DB 테스트는 로컬에서 실행하지 못했으므로 CI 통과 전까지는 검증되지 않은 동작이다.
- 현재 사용자 접근은 #286과 같은 `verify_selection`이 먼저 확인한다(15분 이내 접근 스냅샷, 설치 저장소 목록, branch, 차단). 정지 중에는 403, 저장소가 빠져 있으면 404로 끝나고 Project를 건드리지 않는다.
- `ensure_project`는 같은 소유자·저장소·branch·Integration의 Project가 `suspended`·`disconnected`이면 읽은 generation으로 `transition_connection(active)`를 부른다. 이 전이는 설치 advisory lock 뒤에 Integration·설치의 active·verified·읽기 권한과 설치·저장소 차단 없음을 다시 확인한다.
  재활성화 도중 차단(webhook·reconciliation의 `fence_denials`)이 커밋되면 차단이 이기고 응답은 404다. 같은 요청이 동시에 오면 하나만 전이하고 나머지는 다시 읽은 active Project를 받는다.
- `disconnected → active` 전이를 허용 목록에 더했다(위 #285 절의 목록을 갱신한다). 다른 전이 규칙은 그대로다.
- 재활성화 응답은 같은 `project_id`의 200이고 `connection_state=active`, generation은 1 증가한 값이다(201은 새 Project에만 쓴다).
- 재분석: 재활성화는 소스를 가져오거나 분석을 시작하지 않는다. generation이 바뀌므로 이전 generation에 묶인 파생물(예: `file_summaries`의 `access_generation` 키)은 재사용되지 않고, 이전 분석 결과는 유효한 것으로 보지 않는다.
  웹과 이후 분석 job은 재활성화된 Project를 '분석 전 Project'로 다뤄야 한다. 재분석 job 등록은 분석 job 후속 PR에서 다룬다([미결정] 연결 시점, 이 PR을 막지 않음).
- 삭제 완료 키 해제: 유일 키를 `connection_state <> 'deleted'` 부분 유일 인덱스로 바꿔 `deleted` tombstone은 키를 예약하지 않는다. `deleting`과 다른 상태는 계속 키를 잡는다.

**[확인]** 그 밖의 ApiError: 없는 Integration, 다른 사용자의 Integration, 사용자가 접근할 수 없거나 차단된 저장소, 없는 저장소·branch는 같은 본문의 not_found/404.
자기 Integration이 active가 아니거나 설치 전체 차단·정지·회수, 15분이 지난 사용자 검증은 forbidden/403(재연결로 해결, #284와 같음).
GitHub·토큰 provider 오류는 provider_unavailable/503이고 rate limit만 `Retry-After: 60`을 붙인다. DB 실패는 internal_error/500이다. deletion_pending/503은 아래 #287 조회 절에서 다룬다.

## #287 Project 조회와 접근 차단 (범위 한정)

**[확인]** 2026-12-08 근거: `crates/adapters/src/projects.rs`(`access_project`, `guard_project`), `crates/app/src/projects.rs`,
`crates/app/tests/projects.rs`(`cargo test -p unfolding-app --test projects`, 로컬 Postgres, 작성자 로컬 실행 2026-12-08 통과).
`GET /projects/{project_id}`(세션 쿠키, Origin 불필요한 읽기)는 #286과 같은 조건에서만 열린다. 한 트랜잭션에서 소유자·owner 멤버십으로 Project를 읽고
상태가 active면 읽은 `generation`으로 `guard_project`(공유 잠금)를 통과해야 한다. 200 본문은 생성 응답과 같은
`{"project_id","repository_id","branch","connection_state","generation"}`와 `Cache-Control: no-store`이며 소스·이름·토큰 등 내용은 없다.
ApiError: 잘못된 ID는 invalid_request/400, 세션 없음은 unauthorized/401, 없는·다른 사용자의·`deleted` Project는 같은 본문의 not_found/404,
소유자의 Project가 `suspended`·`disconnected`이거나 저장된 설치/저장소 차단·Integration 비활성으로 guard가 거부하면 forbidden/403(내용 없는 상태 응답),
`deleting`은 deletion_pending/503, DB 실패는 internal_error/500이다. 차단 기록이 커밋돼 있으면(저장소 또는 설치 전체) Project 행이 아직 제한되기 전이어도 403이다.
다른 저장소·사용자의 Project는 영향받지 않는다.
**[확인]** guard는 저장된 상태만 본다. 읽기는 `generation`을 guard에 고정하므로 읽기와 guard 사이에 차단이 커밋되면 403이 된다.

**[추론]** 2026-12-08 구현 근거: `crates/adapters/src/github_repositories.rs`(`Lister::verify_repository`), `crates/app/src/projects.rs`,
`crates/app/tests/projects.rs`(`a_read_rechecks_current_access_and_holds_when_the_provider_cannot_answer`). 로컬에서는 응용 프로그램 제어 정책이 새 빌드 스크립트를 막아 컴파일·테스트를 실행하지 못했으므로 CI 통과 전까지는 검증되지 않은 동작이다.
guard를 통과한 active Project는 응답 전에 `verify_repository`로 현재 접근을 다시 확인한다. #286 생성과 같은 규칙이다: Integration·설치가 active이고 차단 없음,
사용자 접근 스냅샷(#281)이 15분 이내이며 그 스냅샷에 저장소가 있고, 설치 토큰으로 조회한 현재 설치 저장소 목록에도 저장소가 있어야 200이다. 저장소가 목록에서 사라졌거나
스냅샷에서 빠졌거나 스냅샷이 15분을 넘었거나 Integration이 사용 불가면 forbidden/403(재인증 필요, 내용 없음)이다. GitHub·토큰 provider를 응답받지 못하면
provider_unavailable/503이고 rate limit만 `Retry-After: 60`을 붙인다. 저장된 판정은 provider 호출 전에 내려진다: 스냅샷 만료·스냅샷에 없는 저장소는 GitHub 장애 중에도 403이다(503이 재인증 안내를 가리지 않는다). 이 보류는 읽기 응답일 뿐 저장 상태·generation을 바꾸지 않으며 영구 삭제의 증거로 쓰지 않는다.
**[추론]** 사용자 토큰을 저장하지 않으므로(#34 전) 사용자 단위 접근은 마지막 #281 재인증 시점의 스냅샷까지만 증명한다. 그래서 15분 뒤에는 조회도 403이며 웹은 재인증을 안내해야 한다.
**[확인]** 2026-12-14 #498 결정: 상태·메타데이터 조회는 이 15분을 유지하고, 코드 발췌·파생 데이터를 돌려주는 route는 5분 이내 스냅샷만 받는다(더 오래되면 forbidden/403). 사용자 단위 회수는 이 창만큼 늦게 반영되며 "즉시 차단"이 아니다. 근거와 한계는 [developer-data-privacy.md](../docs/security/developer-data-privacy.md#사용자-단위-접근-회수의-반영-시점-498)에 있고, 해당 route(학습 경로·Analysis Review·lesson progress)는 2026-12-15 #504에서 5분 창을 적용했다.

**[미결정]** 이 PR은 #287을 닫지 않는다. 남은 후속:
(1) worker·source fetch·publish 경로의 `guard_project` 연결과 stale job 거부, ~~(2) 정지 해제·저장소 재추가 후 재활성화 흐름과 non-active Project의 재생성 규칙~~(#378 절에서 구현),
(3) 캐시 무효화와 #34/#67 삭제 인계(캐시 목록과 요약 캐시 삭제는 아래 #379 절, 삭제 실행은 #67). route는 #286과 같은 조건(GitHub 로그인 + App 자격 증명 설정)에서만 열린다. #287 이슈는 이 후속이 끝나기 전까지 실제 데이터 사용을 위한 활성화를 막으라고 하므로(#287 Dependencies), 후속 완료 전에는 실제 사용자 데이터로 켜지 않는다. 별도 `type:decision` 이슈는 없다. 조회의 현재 접근 재확인은 위와 같이 들어갔지만, worker·source fetch·publish 경로(1)에는 아직 guard가 없어 지연된 job이 차단 뒤에도 결과를 게시할 수 있다([추론] 이 간극은 합성 데이터 M1 개발 단계에서만 허용된다).

## #59 내 Project 목록

**[추론]** 2026-12-16 근거: `crates/adapters/src/projects.rs`(`list_projects`), `crates/app/src/projects.rs`(`list`), `crates/app/tests/projects.rs`(`the_list_holds_only_own_projects_and_no_metadata_of_blocked_ones`). 로컬에 cargo가 없어 CI 통과 전까지는 검증되지 않은 동작이다.
`GET /projects`(세션 쿠키, Origin 불필요한 읽기)는 호출한 사용자가 owner인 Project 중 `deleted`를 뺀 것을 최신순으로 최대 100개 돌려준다. 200 본문은 `{"projects":[...],"truncated":bool}`와 `Cache-Control: no-store`다.
항목은 `{"project_id","access"}`이고 `access`는 `available`·`blocked`·`deletion_pending` 중 하나다. `available`일 때만 `repository_id`·`branch`·`generation`을 더한다.
`available`은 `read_project`와 같은 저장 조건(active Project·Integration·설치, 읽기 권한, 저장소·설치 차단 없음)에 더해 사용자 접근 스냅샷(#281)이 15분 이내이고 그 스냅샷에 저장소가 있어야 한다.
그 밖의 정지·해제·차단·스냅샷 만료는 `blocked`, `deleting`은 `deletion_pending`이며 둘 다 메타데이터가 없다(단건 조회의 403·503과 같은 정보량). 세션 없음은 unauthorized/401, DB 실패는 internal_error/500이다.
**[제안]** 목록은 저장된 상태만 보고 GitHub를 호출하지 않는다. Project를 열 때 단건 조회가 현재 설치 저장소 목록을 다시 확인하므로, 목록의 `available`은 "열어 볼 수 있음"의 근거가 아니라 안내다. 저장된 저장소 이름은 개요 응답에서만 보내므로 목록에는 없다(#651, 목록의 이름 표시는 [미결정]).

## #379 Project 캐시 무효화와 삭제 인계

**[확인]** 2026-12-09 코드 기준 Project 내용이나 그 파생물을 다시 내줄 수 있는 캐시와 무효화 방식이다.
근거: `crates/adapters/src/ai/summary_cache.rs`·`crates/domain/src/analysis/interpretation/summary.rs`(`Scope`, `SummaryKey`),
`crates/adapters/src/commit_source.rs`(`SourceWorkspace`), `crates/app/src/projects.rs`·`crates/app/src/auth.rs`(`no-store`),
`apps/web/src/shared/api/api.ts`·`apps/web/src/shared/api/projects.ts`(`cache: "no-store"`), `crates/adapters/src/github_installation_token.rs`(토큰 캐시),
`crates/adapters/src/ai/explanation_cache.rs`, `apps/web/src/widgets/knowledge-atlas/model/graph.ts`.

| 캐시 | 위치 | Project 내용 | fence 후 재사용 | 삭제 |
| --- | --- | --- | --- | --- |
| 파일 요약 `file_summaries`(#42) | Postgres, 암호화 | 있음(소스 파생) | 없음. 키에 `project`와 `access_generation`이 들어가 generation이 오르면 새 키는 미스다. | Project 행 FK `ON DELETE CASCADE`(계정 삭제 포함). 행을 남기는 상태 전이에서는 `PgSummaryCache::delete_project` |
| 소스 작업 디렉터리 `SourceWorkspace` | 임시 디렉터리(Unix 0700) | 있음 | 없음. 매번 새 경로를 만든다. | `Drop`에서 삭제 |
| HTTP 응답 | `POST`·`GET /projects`, auth 응답 | 메타데이터 | 없음. `Cache-Control: no-store`, 웹 fetch도 `cache: "no-store"` | 해당 없음 |
| 설치 토큰 | API·worker 프로세스 메모리, (설치, 저장소 집합) 키 | 없음(자격 증명) | 만료 직전까지 재사용된다. | 만료로만 사라진다. |

Project 범위가 아닌 공용 개념 설명 `concept_explanations`(#51)와 웹 `knowledge-atlas`의 합성 그래프 캐시는 Project 내용이 없어 대상이 아니다.

**[확인]** 2026-12-09 `crates/adapters/migrations/20261209120000_link_file_summaries_to_projects.sql`은 기존 Project를 가리키지 않는 요약 행(테스트·측정 이름, 이미 지워진 Project)을 버리고
`file_summaries.project`를 `projects(id)` uuid FK로 바꾼다. 요약 범위 `Scope::project`는 `projects.id`여야 하며, 아니면 저장하지 않고 `CacheError`다.
근거: `crates/adapters/tests/summary_cache.rs`(Project 행 삭제·계정 삭제 cascade, Project가 아닌 범위 거부), [CI run 48229237461](https://github.com/zaewc/unfolding/actions/runs/48229237461) 통과.

**[제안]** #67 삭제 인계: `deleting` Project를 넘겨받은 삭제 흐름은 Project 행을 지워 `file_summaries`·`review_overrides`·`project_members`를 cascade로 지운다.
행을 `deleted` 상태로 남긴다면 `delete_project`로 요약을 먼저 지운다. `jobs.project_id` FK에는 cascade가 없으므로 job 정리 순서는 #67에서 정한다. 삭제 기한은 #101 결정을 따른다.

**[미결정]** 설치 토큰 메모리 캐시는 정지·저장소 제거 뒤에도 만료 전까지 남는다. 조회 경로는 provider 호출 전에 저장된 판정으로 막지만, worker 경로에는 guard가 없다(#377).
회수 뒤 GitHub가 그 토큰을 거부하는지는 확인하지 않았다. fence 시 토큰 캐시 비우기는 #377과 함께 정한다.

## #34 사용자 연결 해제와 자격 증명 저장 정책

**[확인]** 2026-12-08 `POST /integrations/github/disconnect`는 로그아웃과 같은 Origin·세션 쿠키 규칙을 따르며 사용자는 쿠키로만 정한다.
`crates/adapters/src/github_disconnect.rs`가 한 트랜잭션에서 (1) 사용자의 모든 Integration을 `disconnected`로 바꾸고 `accessible_repository_ids`를 지우고,
(2) 사용자의 active·suspended Project를 `disconnected`로 바꾸며 generation을 올리고 그 queued job은 `cancelled`, running job은 `cancel_requested`로 만들고,
(3) 저장된 GitHub 자격 증명 행을 삭제하고, (4) 모든 세션을 폐기한다. 성공은 204와 세션 쿠키 삭제, 실패는 500이며 아무것도 바뀌지 않아 재시도할 수 있다.
running job은 멈추지 않으며 `guard_project`가 worker 경로에 연결되기 전까지(#287 후속 (1)) 결과를 게시할 수 있다.
이미 해제된 사용자에게 adapter `disconnect`를 다시 실행해도 추가 변경은 없다. HTTP 재호출은 세션이 폐기돼 401이다.
App 설정 없이도 route가 열린다. 설치 행과 다른 사용자의 Integration은 바꾸지 않는다.

**[확인]** 2026-12-08 재연결 시 `link_integration`은 `disconnected` 링크를 `pending`(`verified_at` 없음)으로 되돌리며 #281 검증을 다시 통과해야 active가 된다.
`disconnected` Project는 재연결로 복원되지 않는다(재활성화 규칙은 #287 후속 (2)).

**[확인]** 2026-12-09 #386 `link_integration`과 `verify_integration`(`Verifier::verify`)은 같은 트랜잭션에서 인증한 세션 행을 `FOR SHARE`로 잠그고 살아 있을 때만 쓴다. 폐기·만료된 세션은 아무것도 바꾸지 않는다(link는 `None`, verify는 `Forbidden`).
`disconnect`는 세션을 먼저 폐기해 두 경로의 잠금 순서가 같다. 근거: `crates/adapters/tests/github_disconnect.rs`(폐기된 세션, 잠금을 쥔 재연결이 끝난 뒤 해제).

**[확인]** 2026-12-08 코드 기준(`crates/app/src/auth.rs` callback): 로그인 callback은 신원 확인 직후 사용자 OAuth 토큰을 버리고 저장하지 않으며,
저장소 접근은 설치 토큰으로 한다. 봉투 암호화 저장소(`credential_cipher.rs`·`credential_store.rs`, 키 회전 `rewrap_all`)는 있으나 앱에서 쓰지 않는다.

**[제안]** #34 A안: 사용자 OAuth 토큰을 저장하지 않는 현재 방식을 유지하고, 토큰 저장이 필요해지면 위 봉투 암호화 저장소를 쓴다.

**[추론]** 저장된 토큰이 없으므로 서비스가 GitHub 쪽 grant를 폐기할 수단이 없다. App 설치는 다른 사용자와 공유될 수 있어 서비스가 제거하지 않으며,
제거는 GitHub 계정 소유자가 GitHub에서 한다(GitHub 문서로 아직 확인하지 않음).

**[확인]** 2026-11-30 #101 결정(`docs/security/developer-data-privacy.md` #101 절): 연결 해제 시 즉시 접근 차단 후 삭제를 시작하며 주 데이터 삭제 목표는 최대 7일이다(2026-12-21 #588로 5일).
**[미결정]** 삭제 구현·캐시 무효화·물리 삭제는 #379/#67 인계 범위다. "즉시 완전 삭제"를 표시하지 않으며 백업은 자체 만료 주기를 따른다.

## #553 연결 상태 조회 `GET /integrations/github`

**[확인]** 2026-12-16 `GET /integrations/github`는 세션 쿠키로 정한 사용자의 Integration 중 `disconnected`가 아닌 것을 최신순(최대 20개)으로 돌려준다.
응답은 `{integrations:[{integration_id, status, installation_status, account_type, repository_selection}]}`이고 `Cache-Control: no-store`다.
숫자 installation ID와 다른 사용자의 행은 내보내지 않는다. 세션이 없으면 401, 저장소 오류는 500이다.
GitHub를 호출하지 않는 저장된 상태이므로 `active`가 현재 접근 권한의 증명은 아니다. 저장소 목록·Project 조회가 접근을 다시 확인한다.
웹은 이 목록으로 이미 연결한 사용자에게 설치 화면 대신 저장소 선택(`/connect/github/<integration_id>`)을 보여 준다.
근거: `crates/app/tests/github_disconnect.rs`. App 설정 없이도 route가 열린다.

## #558 프로젝트 단위 코드 전송 동의 API

**[확인]** 2026-12-17 설계는 `docs/security/developer-data-privacy.md`의 "프로젝트 단위 코드 전송 동의 설계 (#558)", 저장은 `project_code_transfer_consents`(append-only, 최신 행이 현재 상태)다.

- `POST /projects/{project_id}/code-transfer-consent` 본문 `{"granted": bool, "notice_version": int>0}`(다른 필드는 400). Origin 검사와 소유자 확인(`owned_project`)은 다른 Project 쓰기와 같다. 성공은 204와 `no-store`, 소유자가 아니면 404, 형식 오류는 400.
- **[확인]** 2026-12-25 #630: `GET /projects/{project_id}/code-transfer-consent`는 소유자에게 현재 상태 `{"granted": bool, "notice_version": int|null, "user_consent_usable": bool}`를 `no-store`로 돌려준다. `notice_version`은 유효한 부여가 있을 때만 있다. `user_consent_usable`은 사용자 본인의 `ai_code` 동의가 있고 전송 스위치도 켜져 있을 때만 `true`다. `false`이면 새 부여는 403이고 기존 부여로도 전송하지 않는다. 확인 순서는 ID 형식(400), 세션(401), 소유자(404)다.
- 조회와 철회는 저장된 소유자만 확인하고 GitHub 접근은 확인하지 않는다. 그래서 GitHub 장애나 정지·해제된 Project에서도 된다. 삭제 중이면 조회도 철회도 503 `deletion_pending`이다(삭제 요청이 job을 취소하고, 삭제가 끝나면 동의 기록도 지워진다). 부여는 다른 Project 쓰기처럼 현재 GitHub 접근을 확인한다.
- 부여(`granted: true`)는 사용자 본인의 `ai_code` 동의가 있고 전송 스위치가 켜져 있을 때만 받는다(2026-12-25 #629. 문서용 `ai_text`는 보지 않으며, 그 위에서 받은 예전 부여는 전송을 허가하지 않는다). 아니면 403 `code_transfer_consent_required`이며 아무것도 기록하지 않는다. 원인(사용자 동의 없음·스위치 꺼짐)은 구분해 알리지 않는다. 철회(`false`)는 삭제 중일 때만 빼고 항상 받는다.
- `POST /projects`의 선택 필드 `code_transfer_consent: {"notice_version": int>0}`: Project를 만든 뒤 부여를 기록한다. 사용자 동의가 없으면 Project는 남고 요청은 403이다. 사용자 동의를 한 뒤 같은 요청을 다시 보내면 200(기존 Project)과 함께 부여가 기록된다. 필드가 없으면 아무것도 기록하지 않는다.
- 위 `GET`을 뺀 응답 본문에는 동의 상태를 싣지 않는다. 호출 직전 확인은 `project_code_consent::permit`이다.
- 근거: `crates/app/tests/projects.rs`(`code_transfer_consent_*`, `a_project_can_be_created_with_the_consent_in_one_request`, `the_owner_reads_and_withdraws_the_consent_even_without_github`), `crates/adapters/tests/project_code_consent.rs`(전송 허가).
- **[확인]** 2026-12-17 3단계: `analysis_initial` job은 시작할 때(펜스 확인 직후, 소스 요청 전) 그 프로젝트의 최신 동의 행이 부여이면 그 `seq`를, 아니면(없음·철회) `NULL`을 `analysis_snapshots.code_transfer_consent_seq`에 남긴다. 부여 사실의 증빙일 뿐 권한이 아니며, AI를 부르는 단계는 호출 직전에 `permit`을 다시 받아야 한다(철회하면 큐의 job은 provider 요청과 예산 예약 없이 멈춘다). 지금 job에는 AI 호출이 없어 막을 호출부가 아직 없다(#500 PR B). 같은 SHA의 기존 snapshot은 다시 쓰지 않으므로 처음 만든 때의 값이 남는다. 근거: `crates/app/tests/analysis_initial.rs`.

## #608 분석 시작 `POST /projects/{project_id}/analysis`

**[확인]** 2026-12-24 소유자가 선택한 branch의 현재 commit으로 `analysis_initial` job을 넣는다. 이 요청은 소스를 가져오지도 AI를 부르지도 않는다.

- `UNFOLDING_ANALYSIS_ENABLED`가 `true`일 때만 route가 열린다(기본 `false`면 404).
- 요청 본문은 없다. commit은 서버가 GitHub [branch 조회](https://docs.github.com/en/rest/branches/branches#get-a-branch)의 `commit.sha`(2026-12-24 확인)로 고정하며 클라이언트가 고를 수 없다.
- 검사 순서: Origin, 세션, 사용자별 한도(#509), 소유자와 활성 상태, 현재 GitHub 접근(스냅샷 15분 이내), branch의 commit. 마지막으로 Project의 활성 상태·generation 확인과 job 추가를 한 트랜잭션에서 한다. 확인하는 동안 차단된 Project에는 job이 들어가지 않는다.
- 성공은 202와 `no-store`, 본문은 `{"target_sha": string, "ai": bool, "started": bool}`이다.
  - `ai`: 코드 전송이 지금 허용되면(#558 `permit`) `true`다. 아니면 `false`이고 AI 없이 분석한다. 원인은 구분하지 않는다. `true`여도 job은 AI 단계마다 허가를 다시 확인한다.
  - `started`: 이번 요청이 job을 넣었으면 `true`다. 그 commit이 이미 현재 게시이면(`ai`가 `true`면 후보가 있는 게시만) `false`다. 또 job의 중복 방지 키(Project·generation·commit·분석기 버전·`ai`·요청 때의 현재 게시 snapshot)가 같은 job이 대기·실행 중이거나 성공했으면 새로 넣지 않고 `false`다(#606).
- 오류:

| 상태 | 경우 |
| --- | --- |
| 400 | 잘못된 Project ID |
| 401 | 세션 없음 |
| 403 | 잘못된 Origin, 정지·해제된 Project, 접근 상실, 오래된 접근 스냅샷(재인증 필요) |
| 404 | 없는 Project, 다른 사용자의 Project, 삭제된 branch |
| 429 | 사용자별 한도 초과(`Retry-After`) |
| 503 | GitHub 장애나 한도(한도일 때만 `Retry-After`), 삭제 중인 Project(`deletion_pending`) |

- 응답과 로그에 저장소 이름과 branch를 싣지 않는다.
- **[확인]** 2026-12-26 [#606](https://github.com/zaewc/unfolding/issues/606)(`crates/app/tests/analysis_start.rs`의 `a_rewound_branch_starts_again_and_a_published_commit_does_not`): job의 중복 방지 키에 Project generation과 요청 때의 현재 게시가 들어가서, 재활성화한 Project나 이미 분석한 이전 commit으로 되돌린 branch에서 같은 commit을 다시 분석할 수 있다. 형식은 바뀌지 않았다. 정책은 [저장소 분석](../docs/architecture/repository-analysis.md)의 "게시 조건과 중복 방지 키"에 있다.
- 진행 상태는 아래 #69의 `GET`으로 읽는다.
- 근거: `crates/app/tests/analysis_start.rs`(GitHub는 로컬 fixture).

## #69 분석 상태 `GET /projects/{project_id}/analysis`

**[확인]** 2026-12-25 가장 최근 `analysis_initial` job의 상태를 읽는다. AI 한도에 막혀 대기하는 이유와 재개 시각을 사용자에게 알리기 위한 것이다.

- #608의 시작 route와 함께 `UNFOLDING_ANALYSIS_ENABLED`가 `true`일 때만 열린다.
- 검사와 오류는 `GET /projects/{project_id}`와 같다(#287). 분석 결과를 싣지 않으므로 사용자 접근 스냅샷은 파생 데이터의 5분이 아니라 Project 상태의 15분까지 받는다(#498 결정, `docs/security/developer-data-privacy.md`). 한도 대기는 5분보다 길다.
- 성공은 200과 `no-store`, 본문은 `{"run": null | {...}}`이다. Project를 만들거나 다시 연결한 뒤(현재 generation) 시작한 분석이 없으면 `null`이다.

| 필드 | 값 |
| --- | --- |
| `target_sha` | 분석하는 commit |
| `ai` | 시작할 때 정한 AI 사용 여부. `false`면 기능·기술 후보를 만들지 않는다 |
| `state` | `queued`, `running`, `cancel_requested`, `succeeded`, `failed`, `cancelled` |
| `wait` | `queued`일 때만. `queue`(차례 대기), `budget`(플랫폼 일일 예산), `daily_limit`(공급자 일일 한도), `user_limit`(사용자별 일일 상한), `retry`(일시 오류 뒤 재시도) |
| `resumes_at` | 다시 실행할 시각(UTC, RFC 3339). 대기 시각이 정해진 `queued`에만 있다. 이 시각 이후 worker가 가져가야 시작하므로 시작을 보장하지 않는다 |
| `failure` | `failed`일 때만. `limit`(한도 대기가 최대 시간을 넘었거나 하루 한도보다 큰 호출), `scope_exceeded`, `permission_lost`, `commit_not_found`, `consent_required`, `source_unavailable`(GitHub 장애·한도), `source_unsupported`(안전하게 풀 수 없는 소스), `verification_failed`, `provider_unavailable`(AI 공급자), `internal` |

- job의 내부 오류 코드, 저장소 이름, branch, 처리 단계는 싣지 않는다. 처리 단계는 job이 저장하지 않는다.
- 서버는 읽을 때마다 GitHub에 접근을 다시 확인하므로 짧은 간격으로 반복해 부르지 않는다. 사용자별 한도(#509)는 `GET /projects/{project_id}`와 같이 걸지 않는다.
- 근거: `crates/app/tests/analysis_status.rs`(GitHub는 로컬 fixture).

## #552 webhook이 늦은 재연결

**[확인]** 2026-12-17 사용자 인증이 webhook 관찰보다 먼저 끝나면(`syncing`) reauthorize callback은 같은 설치에 대한 새 일회용 reauthorize state를 발급해 `unfolding_reconnect` 쿠키(HttpOnly, SameSite=Lax, `Path=/integrations/github`, 10분)에 둔다. 다른 결과에서는 이 쿠키를 지운다.
`GET /integrations/github/reconnect`는 세션이 있고 쿠키가 있을 때만 그 state로 GitHub 사용자 인증 URL로 303한다(쿠키는 이때 지운다). 세션이나 쿠키가 없으면 `invalid`다. 이 라우트는 state를 소비하지 않고 아무것도 묶지 않는다.
이미 설치된 App은 GitHub가 설치 화면에서 setup URL을 부르지 않으므로, 이 경로가 설치 삭제 없이 이어 가는 유일한 방법이다.
설치 ID는 여전히 단독으로 신뢰하지 않는다. 이어진 callback은 같은 사용자·세션의 state를 소비하고 #281 Verifier가 사용자 토큰으로 접근을 확인한다. 사용자가 볼 수 없는 설치(위조·타인)는 `invalid`다.
근거: `crates/app/tests/github_connect.rs`(`a_late_webhook_can_be_finished_by_reconnecting_without_the_install_page`, `a_remembered_installation_the_user_cannot_see_is_still_invalid`). 웹은 `syncing`에서 "다시 확인" 링크를 보여 준다.

## #559 프로젝트 삭제 요청 `DELETE /projects/{project_id}`

**[확인]** 2026-12-17 소유자가 자기 Project의 삭제를 요청한다. Origin·세션 규칙은 `DELETE /account`와 같다(403 Origin, 401 세션).
- 소유자의 `active`·`suspended`·`disconnected` Project는 한 트랜잭션에서 `deleting`으로 바뀌고 generation이 1 오른다. 대기 중인 job은 `cancelled`, 실행 중인 job은 취소 요청이 걸린다. 응답은 202 `{"state":"deleting"}`와 `no-store`다.
- 이미 `deleting`이면 아무것도 바꾸지 않고 같은 202다(멱등).
- 다른 사용자의 Project, 없는 ID, 형식이 잘못된 ID, `deleted`는 구분되지 않는 같은 404다. 응답과 로그에 저장소 이름·ID를 싣지 않는다.
- GitHub 접근을 다시 확인하지 않는다. 저장소 접근을 잃은 소유자도 삭제할 수 있다.
- 요청 즉시 모든 Project 읽기는 `deleting`을 거부한다(503 `deletion_pending`). 소유 데이터 삭제와 `deleted` 전환은 worker sweep(#67)의 일이며 목표는 #101의 5일이다(#588). 이 PR은 sweep을 포함하지 않는다.
근거: `crates/app/tests/projects.rs`(`the_owner_starts_deletion_and_access_stops_at_once`, `an_owner_who_lost_repository_access_can_still_delete`).
