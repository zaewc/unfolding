# GitHub 연결 계약

> **[확인]** 2026-12-02 #279의 설치·사용자 Integration, #285의 Project 영속화(설치·저장소 차단 반영)와 #280 part A 설치 webhook 수신 계약이다.
> 근거: `crates/domain/src/github_integration.rs`, `crates/adapters/src/github_integrations.rs`,
> `crates/adapters/migrations/20261201154000_create_github_integrations.sql`, `crates/adapters/src/projects.rs`,
> `crates/adapters/migrations/20261201170000_create_projects.sql`.
> 범위: Integration·Project 합성 메타데이터 저장소와 기존 `POST /webhooks/github`의 설치 이벤트 수신(#280 part A).
> 새 HTTP endpoint는 없다. webhook 응답·ApiError 매핑은 아래 '설치 webhook 수신' 절에 있다.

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
검증 함수는 독립적인 GitHub 검증을 끝낸 내부 호출자용이며 현재 연결된 호출자는 없다.
`verified_installation(user_id, integration_id)`은 양쪽 active·검증 시각·필수 읽기 권한을
만족할 때만 설치 UUID를 반환하고 나머지는 None, DB 실패는 오류다.
이 값은 권한 증명이 아니며 실제 사용에는 현재 GitHub 접근과 ProjectMember 검사가 필요하다.

~~**[미결정]** #31의 메타데이터 보관·연결 해제 후 삭제 및 실데이터 허용 범위는 소유자 결정 전이다.~~
(2026-12-01 #31 소유자 답변으로 대체됨. 아래 #285 절 참고.)
합성 fixture만 사용한다. 사용자 삭제 시 해당 Integration은 cascade 삭제되며 공유 설치는 남는다.
live reconciliation·현재 접근 검증·callback·HTTP 계약은 후속 이슈 범위다.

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
deleted tombstone도 이 키를 예약한다. 재연결·키 재사용 정책은 별도 결정이 필요하다.

**[확인]** `read_project(owner_id, id)`는 owner 멤버십과 양쪽 연결 상태를 검사하며
active Project만 Some(Project), 다른 사용자·차단·대상 없음은 None, DB 실패는 오류다.
연결 상태는 분석 진행과 독립된 active/suspended/disconnected/deleting/deleted다.
`transition_connection`은 owner 멤버십·예상 generation과 허용 전이를 검사하고 성공 시 generation을
1 증가시켜 true, 불일치는 false를 반환한다. active→suspended/disconnected/deleting,
suspended→active/disconnected/deleting, disconnected→deleting, deleting→deleted만 허용한다.
재활성화 전 현재 접근 확인은 호출자 책임이다. deleted는 되살리지 않는다.
기존 jobs.project_id에 값이 있으면 마이그레이션은 명시적 owner 매핑을 요구하며 실패한다.
빈/NULL 참조는 유지하고 새 FK는 이후 고아 참조를 거부한다(자동 삭제·임의 매핑 없음).

**[확인]** 2026-12-02 근거: `crates/adapters/src/projects.rs`, `crates/adapters/tests/projects.rs`(로컬 Postgres 통과).
같은 App·환경·설치에 설치 차단(repository_id=0) 또는 Project의 repository_id 차단이 있으면
`read_project`는 None, `create_project`는 None을 반환하고 `transition_connection`의 active 복귀는 false다.
다른 저장소 차단은 이 Project를 숨기지 않는다. 해제·삭제 즉시 접근 차단(#31 소유자 답변, #101)에 따라
연결 상태를 바꾸지 않고 차단 기록만으로 즉시 막는다.

**[확인]** 2026-12-01 #31 소유자 답변으로 위 #279 당시 보관 미결정은 갱신됐다.
repo/설치/Project 메타데이터도 해제·삭제 즉시 접근 차단, 주 데이터 7일 이내 삭제 목표다(#101).
게이트 전 합성/공개 저장소만 허용하며 실제 비공개 메타데이터도 제외한다.
HTTP·ApiError·분석 시작·회수 이벤트 처리·물리 삭제 실행은 이 슬라이스에 없다(#286/#287 후속).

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

**[미결정]** live reconciliation·fence 검증 worker 등록·차단 해제는 별도 PR에서 구현한다.
현재 작업은 영속 대기만 하며 상태 복구를 완료하지 않는다. #280은 열어 둔다.
실제 비공개 메타데이터는 #31 소유자 답변과 #99/#101 게이트에 따라 계속 금지한다.
