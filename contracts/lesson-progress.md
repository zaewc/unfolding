# 레슨 진척 기록 계약

> **[제안]** 2026-12-10 #434 세션 사용자가 개념(모듈) 하나의 레슨 진척(시작·연습 완료)을 기록하는 `POST /projects/{project_id}/progress` 계약이다. 구현은 `crates/app/src/lesson_progress.rs`(route)와 `crates/adapters/src/learning_paths.rs`의 `record`(저장)다.
> **[확인]** 2026-12-10 진척 규칙은 도메인 `crates/domain/src/learning/mastery.rs`의 `LessonProgress`(#57)와 `crates/domain/src/learning/progress.rs`의 `completed_concepts`(#427)를 따른다. 한 번 검증한 개념은 새 레슨 버전에서도 완료로 남고 재검증 필요는 따로 표시한다.
> **[제안]** 같은 규칙이 `docs/architecture/domain-model.md` 불변 조건 5에 제안으로 적혀 있다.
> **[제안]** 검증(Verified)은 클라이언트 요청으로 기록하지 않는다. 평가 채점 경로가 서버에서 `record`로 기록한다. 그 경로의 HTTP 계약은 아직 없다.

## 요청

**[제안]** `POST /projects/{project_id}/progress`. 세션 쿠키 인증, `Origin`이 웹 origin과 같아야 한다(#286 `POST /projects`와 같음). 본문은 JSON 4 KiB 이하이고 모르는 필드는 거부한다.

```json
{ "concept": "react.state", "lesson_version": "v2", "event": "start" }
```

| 필드 | 의미 |
| --- | --- |
| `concept` | 모듈의 안정 키. [학습 경로 읽기 계약](learning-paths.md)의 `modules[].concept`. 현재 게시 경로 중 하나에 있어야 한다 |
| `lesson_version` | 사용자가 연 레슨 버전. 1–128자 ASCII 출력 문자 |
| `event` | `start`(그 버전을 연다) 또는 `practice`(그 버전의 연습을 마쳤다) |

## 인증과 소유 확인

**[제안]** 학습 경로 읽기와 같은 확인(#287 owner 멤버십, `guard_project`, `verify_repository`)을 모두 통과한 뒤에만 진척을 읽고 쓴다. 기록은 `guard_project`가 고정한 generation 아래 한 트랜잭션에서 하고, 같은 개념의 동시 기록은 행 잠금으로 서로 덮지 않는다.

## 응답 (200)

**[제안]** 모든 응답(오류 포함)의 헤더는 `Cache-Control: no-store`다.

```json
{
  "concept": "react.state",
  "stage": "learning",
  "version": "v2",
  "last_verified": "v1",
  "needs_reverification": true
}
```

| 필드 | 의미 |
| --- | --- |
| `stage` | `not_started`·`learning`·`practiced`·`verified` |
| `version` | 지금 학습 중인 레슨 버전 |
| `last_verified` | 마지막으로 평가를 통과한 버전. 새 버전을 열어도 지워지지 않는다. 값이 있으면 그 개념은 완료다 |
| `needs_reverification` | 예전 버전을 검증했지만 현재 버전은 아직 검증하지 않았다 |

**[확인]** 2026-12-10 전이 규칙(`crates/domain/src/learning/mastery.rs`의 `LessonProgress::start`·`practice`): 같은 버전을 다시 열면 그대로다. 다른 버전을 열면 Learning이 되지만, 마지막으로 검증한 버전으로 돌아오면 Verified다. `practice`는 현재 연 버전에만 적용된다.

## 오류

**[제안]** 공통 `ApiError` 본문을 쓴다. 상태 의미는 [학습 경로 읽기 계약](learning-paths.md)과 같다. 소유 확인 뒤 Project가 바뀌면 새 상태로 답하고, generation만 바뀌어 여전히 접근 가능하면 한 번 다시 기록한다(읽기와 같음).

| 상태 / code | 조건 |
| --- | --- |
| 400 `invalid_request` | `project_id`가 UUID가 아님, 본문이 형식에 맞지 않음, 현재 게시 경로에 없는 개념, 도메인이 거부한 전이(다른 버전의 연습 등) |
| 401 `unauthorized` | 세션 없음·무효 |
| 403 `forbidden` | `Origin`이 다름, 또는 학습 경로 읽기 계약의 403 조건(정지·연결 해제·차단·접근 스냅샷 만료 등) |
| 404 `not_found` | 없는 Project, 다른 사용자의 Project, `deleted` Project(구분 불가) |
| 503 `deletion_pending` | Project가 `deleting`. retryable |
| 503 `provider_unavailable` | GitHub·토큰 provider가 응답하지 않음. rate limit만 `Retry-After: 60` |
| 500 `internal_error` | DB 실패 |

**[제안]** 거부된 기록은 아무것도 쓰지 않는다. 오류 응답에는 진척 필드가 없다.

## 보안과 로그

- **[제안]** 로그에는 request_id, 상태, 오류 code만 남긴다. 개념 키·레슨 버전·레슨 본문은 남기지 않는다.
- **[확인]** 2026-12-10 진척은 프로젝트(소유자) 삭제 때 cascade로, 차단된 프로젝트는 게시 snapshot과 같은 보관 시계로 `learning_paths::purge_blocked`가 지운다(#479).
