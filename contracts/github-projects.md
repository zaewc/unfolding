# GitHub 연결 계약

> **[확인]** 2026-12-01 #279의 설치·사용자 Integration 영속화 계약이다.
> 근거: `crates/domain/src/github_integration.rs`, `crates/adapters/src/github_integrations.rs`,
> `crates/adapters/migrations/20261201154000_create_github_integrations.sql`.
> 범위: 합성 메타데이터 저장소와 기존 `POST /webhooks/github`의 설치 이벤트 수신(#280 part A).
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

**[미결정]** #31의 메타데이터 보관·연결 해제 후 삭제 및 실데이터 허용 범위는 소유자 결정 전이다.
합성 fixture만 사용한다. 사용자 삭제 시 해당 Integration은 cascade 삭제되며 공유 설치는 남는다.
live reconciliation·현재 접근 검증·callback·Project·HTTP 계약은 후속 이슈 범위다.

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
