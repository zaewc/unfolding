# API 계약

> **[확인]** 2026-11-28 #20에서 채택한 API 계약 위치다. Rust 공통 오류 타입은 `crates/app/src/error.rs`에 있다.
> **[확인]** 2026-11-28 #24에서 `/health`·404/405 응답과 요청 ID 미들웨어에 연결했다.
> **[미결정]** OpenAPI 계약 파일·클라이언트 타입 생성기는 아직 없다.
> **[제안]** API 구현 이슈에서 계약을 도입하고 Rust·TypeScript 모델의 수동 중복을 최소화한다.

권한 검증은 서버가 수행한다. 이 디렉터리의 존재를 API나 클라이언트 생성 검증으로 해석하지 않는다.

**[확인]** 2026-12-01 [GitHub 연결 계약](github-projects.md)은 #279의 설치·Integration 저장소를 정의한다(HTTP endpoint 없음).
**[확인]** 2026-12-10 [레슨 읽기 계약](lessons.md)은 #435의 `GET /projects/{project_id}/lessons/{lesson_id}` 응답·오류를 정한다(v1 승인, 미구현, [#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)).

**[확인]** 2026-12-10 [학습 경로 읽기 계약](learning-paths.md)은 #436의 기능·기술 경로, 모듈 순서, 개념 키 진척, 모듈 링크 응답과 HTTP 오류(400–503)를 정의한다(v1 승인, 서버 구현 #434).

**[제안]** 2026-12-10 [레슨 진척 기록 계약](lesson-progress.md)은 #434의 `POST /projects/{project_id}/progress` 요청·응답·오류를 정의한다(구현 #434).

**[확인]** 2026-12-10 [코드 흐름 읽기 계약](code-flow.md)은 #437의 기능 흐름·코드 참조 읽기 API를 정의한다(v1 승인, 구현 없음).

**[확인]** 2026-12-12 [프로젝트 개요·Atlas 읽기 계약](project-overview.md)은 #476의 표시 이름, 분석 범위, 노드·관계와 경로 제목 연결을 정의한다(v1 승인, 서버 구현 koreahghg, [#476 소유자 결정](https://github.com/zaewc/unfolding/issues/476#issuecomment-7656643800)).

**[제안]** 2026-12-13 [Analysis Review 계약](analysis-review.md)은 #301의 후보·override 읽기 API를 정의한다(쓰기 API와 웹 연결은 후속).

**[확인]** 2027-01-02 [AI 공급자 삭제 요청 읽기 계약](ai-provider-deletions.md)은 #587의 `GET /me/ai-provider-deletions` 응답·오류를 정의한다(구현 #587).

## 공통 오류 응답

**[확인]** 2026-11-28 `ApiError`는 `error` 안의 code·message·action·retryable·request_id를
JSON으로 직렬화한다. 분류는 입력·인증·인가·예산·공급자·근거·삭제·404·405·내부 오류다.
안내는 정적 문자열이며 내부 스택·공급자 원문을 받는 필드는 없다. 요청 ID는 상관관계 식별자다.
HTTP 상태·재시도 정책의 정본은 Rust 타입이며 실제 기능의 구현을 뜻하지 않는다.
**[확인]** 2026-12-15 #509 요청 한도를 넘으면 `429 rate_limited`(`retryable: true`)와 `Retry-After`(RFC 9110 §10.2.3 delay-seconds)로 답한다(출처: `crates/app/src/error.rs`, `crates/app/tests/rate_limit.rs`). 예산 소진 `429 budget_exceeded`(재시도 불가)와는 다른 코드다. 대상 라우트와 설정은 [개발 환경](../docs/development.md#요청-한도--509)에 있다.
**[확인]** 2026-11-28 `/health`는 `{"status":"ok"}`를 반환한다. DB·공급자 readiness 검사는 아니다.
모든 응답의 `X-Request-Id`는 오류 body의 request_id와 일치한다. 입력 ID는 1–64자의 영문·숫자·
`-_.`만 허용하고, 누락·중복·그 외 값은 새 UUID로 바꾼다. 인증·인가의 근거로 사용하지 않는다.
