# GitHub 연결 계약

> **[확인]** 2026-12-01 #279의 설치·사용자 Integration 영속화 계약이다.
> 근거: `crates/domain/src/github_integration.rs`, `crates/adapters/src/github_integrations.rs`,
> `crates/adapters/migrations/20261201150000_create_github_integrations.sql`.
> 범위: 합성 메타데이터 저장소. HTTP endpoint·ApiError 추가는 없다.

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
webhook·현재 접근 검증·callback·Project·HTTP 계약은 #280 이후 후속 이슈 범위다.
