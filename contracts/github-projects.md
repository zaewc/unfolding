# GitHub 연결 계약

> **[확인]** 2026-12-01 #279의 설치·Integration 영속화와 #281의 연결 시 사용자 접근 검증 계약이다.
> 근거: `crates/domain/src/github_integration.rs`, `crates/adapters/src/github_integrations.rs`,
> `crates/adapters/migrations/20261201154000_create_github_integrations.sql`.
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
`verify_integration`은 재인증 만료 시각도 받아 같은 UPDATE 조건(`만료 > now()`, DB 시계)으로
검사하므로 만료 뒤에는 활성화가 저장되지 않고 false다. 활성화 완료 후의 만료는 영향이 없다.
검증 함수는 독립적인 GitHub 검증을 끝낸 내부 호출자용이며 현재 호출자는 아래 #281 Verifier뿐이다.
`verified_installation(user_id, integration_id)`은 양쪽 active·검증 시각·필수 읽기 권한을
만족할 때만 설치 UUID를 반환하고 나머지는 None, DB 실패는 오류다.
이 값은 권한 증명이 아니며 실제 사용에는 현재 GitHub 접근과 ProjectMember 검사가 필요하다.

**[미결정]** #31의 메타데이터 보관·연결 해제 후 삭제 및 실데이터 허용 범위는 소유자 결정 전이다.
합성 fixture만 사용한다. 사용자 삭제 시 해당 Integration은 cascade 삭제되며 공유 설치는 남는다.
webhook·callback·Project·HTTP 계약은 후속 이슈 범위다. 현재 접근 검증은 아래 #281 절이 다룬다.

## #281 연결 시 사용자 접근 검증

**[확인]** 2026-12-01 `github_user_access::Verifier::verify`는 서비스 사용자 UUID와
Integration UUID, 짧은 재인증의 `Authorization`을 받는다. 저장소에서 사용자 소유권,
로그인 GitHub 숫자 ID와 Integration의 일치, active 설치와 필수 읽기 권한을 확인한다.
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
