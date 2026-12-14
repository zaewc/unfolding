# 레슨 읽기 계약

> **[확인]** 2026-12-10 #435 레슨 하나를 읽는 `GET /projects/{project_id}/lessons/{lesson_id}`의 요청·응답·오류 계약이며 v1로 승인됐다([#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)). 본문의 [확인] 규칙은 이 승인이 근거다.
> **[확인]** 2026-12-10 구현 담당: 서버 route는 wook10(#52 저장 구현), 웹 타입 정렬은 cfcromn. 웹은 서버 route가 병합된 뒤에만 `not-connected`를 실제 호출로 바꾼다([#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)).
> **[확인]** 2026-12-10 main 기준 이 route와 레슨 저장소는 없다(`rg -n "lesson" crates/app/src crates/adapters/migrations`에 route·테이블 없음). 웹 `readLesson()`은 항상 `not-connected`를 돌려준다.
> 근거: `crates/domain/src/learning/lesson.rs`(`Step`·`Section`·`Lesson`·`LessonDraft`), `assessment.rs`(`QuestionView`·`BodyView`),
> `mastery.rs`(`Stage`·`needs_reverification`), `stale.rs`(`Stale`), `apps/web/src/_pages/lesson/model/lesson.ts`·`question.ts`, [GitHub 연결 계약](github-projects.md) #287 절.
> 범위: 게시된 레슨 읽기만. 연습 채점·답안 제출, 레슨 생성·재생성, 경로(#436)·코드 흐름(#437)·진척 저장(#434)은 범위 밖이다.

## 요청

**[확인]** `GET /projects/{project_id}/lessons/{lesson_id}`. 세션 쿠키로 인증하고, 읽기라 `Origin` 검사는 없다(#287 조회와 같다).
`project_id`는 UUID, `lesson_id`는 1~64자의 영문·숫자·`-_`인 불투명 ID다. 형식이 틀리면 invalid_request/400이다. 본문·query는 없다.
웹 route `/projects/[projectId]/lesson/[lessonId]`의 두 path 값을 그대로 넘긴다. URL의 `from`·D4 문맥 값은 보내지 않는다.

**[확인]** 2026-12-10 `lesson_id`는 레슨(개념·모듈 단위로 버전이 바뀌어도 같은 ID)이고 응답은 그 레슨의 현재 게시 버전이다([#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)).
한 번 검증한 개념은 새 버전에서도 완료로 남는 규칙과 맞는다.

## 인가와 소유권 확인

**[확인]** 서버는 응답 전에 #287 `GET /projects/{project_id}`와 같은 순서로 확인한다. 하나라도 실패하면 레슨 내용은 한 글자도 내지 않는다.

1. 세션 확인. 없음·무효는 unauthorized/401.
2. 한 트랜잭션에서 소유자·owner 멤버십으로 Project를 읽고 `generation`을 고정해 `guard_project`를 통과한다.
3. guard를 통과한 active Project는 `owned_derived_project`(`verify_repository_within`과 `DERIVED_ACCESS_FRESH_SECS`)로 현재 접근(5분 이내 사용자 스냅샷, 현재 설치 저장소 목록)을 다시 확인한다. `verify_repository`는 15분이라 쓰지 않는다.
4. 레슨이 그 Project에 속하고 게시 상태인지 확인한다. 다른 Project의 `lesson_id`는 없는 레슨과 같다.

**[확인]** 2026-12-10 1~3의 동작과 오류는 [GitHub 연결 계약](github-projects.md) #287 절에 있다. 그 절의 [미결정] 후속이 끝나기 전에는 실제 사용자 데이터로 켜지 않는다.

## 응답

**[확인]** 200, `Content-Type: application/json`, `Cache-Control: no-store`.

```json
{
  "lesson_id": "l-01",
  "project_id": "8a6f…",
  "title": "주문 저장을 한 번에 확정하기",
  "version": {
    "lesson": "lv-…",
    "generator": "project-lesson-v1",
    "content_sha256": "64자 hex"
  },
  "snapshot_sha": "40자 hex",
  "minutes": 7,
  "sections": [
    { "step": "discover", "body": "…", "references": ["src/order.rs:10-24"] },
    { "step": "understand", "body": "…", "references": [] },
    { "step": "practice", "body": "…", "references": [] },
    { "step": "apply", "body": "…", "references": [] },
    { "step": "review", "body": "…", "references": [] }
  ],
  "freshness": { "state": "current", "changed": [], "needs_review": false },
  "progress": { "stage": "learning", "needs_reverification": false },
  "practice": {
    "grading": "unsupported",
    "version": { "lesson": "lv-…", "assessment": "av-…" },
    "questions": [
      { "id": "q1", "prompt": "…", "type": "multiple_choice", "options": [{ "id": "a", "text": "…" }], "multiple": false }
    ]
  }
}
```

| 필드 | 뜻 | 근거·표기 |
| --- | --- | --- |
| `title` | 레슨 제목 | **[확인]** 2026-12-10 개념 이름에서 만든다: `LessonDraft.concept`(개념 ID)로 카탈로그 `Concept.title`을 찾는다. 생성 출력에는 별도 제목이 없다([#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)). |
| `version.lesson` | 게시된 레슨 버전 ID. 연습 문항 버전쌍의 `lesson`과 같다. | [확인] 저장 모델이 정한다. |
| `version.generator` | 생성 지시문 버전 | [확인] `LESSON_VERSION` = `project-lesson-v1` |
| `version.content_sha256` | `lesson` JSON의 SHA-256(hex) | [확인] `LessonDraft.content_sha256` |
| `snapshot_sha` | 레슨이 고정한 분석 대상 commit SHA | [확인] `LessonDraft.snapshot_sha` |
| `minutes` | 학습 시간(분) | [확인] `Lesson.minutes`. [확인] 3~10 |
| `sections` | 정확히 5개, 순서 `discover`→`understand`→`practice`→`apply`→`review` | [확인] `Step`(snake_case)·`Section`(`deny_unknown_fields`) |
| `sections[].references` | 근거. `path:start-end`(1부터, 끝 포함) 문자열, 기준은 `snapshot_sha`의 파일 | [확인] `Excerpt::reference`·`parse_reference` |
| `freshness` | 게시 뒤 참조 파일이 바뀌었는지 | [확인] `stale::plan`의 `Stale`. `state`는 `current`·`stale`, `changed`는 바뀌었거나 사라진 경로(정렬), `needs_review`는 검증을 마친 레슨이라 다시 확인해야 하는지 |
| `progress` | 요청 사용자의 진행 단계 | [확인] `Stage`(`not_started`·`learning`·`practiced`·`verified`)·`needs_reverification` |
| `practice` | 연습 문항. 문항이 없으면 필드를 뺀다. | [확인] 문항 모양은 `QuestionView`(`type` tag, snake_case). 정답·정답 개수는 없다. |
| `practice.grading` | 항상 `"unsupported"` | [확인] 아래 절 |

**[확인]** 코드 발췌 본문 필드는 v1에 없다. 근거는 경로·줄 범위·`snapshot_sha`만 준다(웹도 "발췌 본문은 코드 근거 연결 후 표시"로 둔다).
`sections[].body`는 생성된 설명이며 사용자 코드를 인용할 수 있으므로 발췌와 같은 보호 대상이다.

**[확인]** stale은 오류가 아니다. 참조 파일이 바뀌어도 200으로 게시된 버전을 주고 `freshness.state=stale`로 표시한다. 재생성은 읽기 요청이 시작하지 않는다.

### 채점 미지원

**[확인]** v1은 채점을 제공하지 않는다. `practice.grading`은 항상 `"unsupported"`이고 답안 제출 endpoint와 문항별 결과(`results`)는 없다.
웹은 제출을 서버로 보내지 않는다. 채점 계약(#55 결정적 채점, #56 AI 채점)은 별도 이슈이며, 그때 `grading` 값을 늘린다.
**[확인]** 2026-12-10 `PracticeQuestion`은 `onSubmit` 없이 제출을 시도하면 "채점 연결 전이라 답안을 보내지 않았습니다."를 보인다.

## 오류

**[확인]** 모든 오류는 [공통 오류 응답](README.md)의 `ApiError` 본문이며 레슨 필드를 포함하지 않는다. 의미는 #287 조회와 같고 웹 매핑은 #404 Overview와 같다.

| 상태 | code | 조건 | 웹 상태 |
| --- | --- | --- | --- |
| 400 | invalid_request | `project_id`·`lesson_id` 형식 오류 | `not-found`([확인] 2026-12-10 `apps/web/src/_pages/project-overview/model/project.ts` `fetchProject`도 400·404를 not-found로 본다) |
| 401 | unauthorized | 세션 없음·무효 | `/`로 이동([확인] 2026-12-10 `LessonPage.tsx`가 signed-out을 `redirect("/")`로 이미 처리) |
| 403 | forbidden | 권한 회수: Project `suspended`·`disconnected`, 설치·저장소 차단, Integration 비활성, 5분이 지난 사용자 스냅샷, 현재 설치 목록에 저장소 없음 | `revoked` |
| 404 | not_found | 없는·다른 사용자의·`deleted` Project, 없는·다른 Project의·미게시 레슨. 모두 같은 본문 | `not-found`(없는 레슨·남의 레슨·생성 전 레슨을 구분하지 않는 문구) |
| 503 | deletion_pending | Project `deleting`(삭제 진행 중) | `deleting` |
| 503 | provider_unavailable | 현재 접근을 GitHub에서 확인하지 못함. rate limit만 `Retry-After: 60` | `error`(재시도) |
| 500 | internal_error | DB 실패 | `error`(재시도) |

**[확인]** 2026-12-10 403·503 deletion_pending·provider_unavailable의 의미는 [GitHub 연결 계약](github-projects.md) #287 절, 웹 매핑은 #404(Overview의 `fetchProject`)에 있다.
**[확인]** 404는 다른 사용자의 Project·레슨 존재를 드러내지 않는다. 저장된 판정(스냅샷 만료 등)은 provider 호출 전에 내려 503이 403을 가리지 않는다(#287과 같다).
**[확인]** 2026-12-10 레슨이 아직 생성 전이거나 한도로 대기 중일 때(웹 `limit` 상태)도 v1은 404로 두고 경로 계약(#436)의 모듈 준비 상태에서 보인다([#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999), 코드 흐름의 미분석 기능과 같은 처리).

## 보안·로그

- **[확인]** 소유권 확인(위 1~4)을 통과하기 전에는 어떤 레슨 필드도 응답·오류 본문·헤더에 넣지 않는다.
- **[확인]** `body`·`title`·문항 `prompt`·선택지·코드 발췌 본문은 서버·웹 로그, 오류 메시지, 추적 속성에 남기지 않는다. 로그는 request_id·project_id·lesson_id·상태 코드만 쓴다.
- **[확인]** 정답(`QuestionKind`의 `correct`·`order`·허용 답안)은 응답에 없다. 도메인 `Question`의 `Debug`가 ID만 출력하는 규칙을 그대로 따른다.
- **[확인]** 응답 문자열은 신뢰하지 않는 입력이다. 웹은 텍스트로만 렌더링하고 HTML·Markdown으로 해석하지 않는다.

## 버전 관리

- **[확인]** 경로 버전 접두사는 두지 않는다. 필드 추가는 호환 변경이고, 웹은 모르는 필드를 무시한다.
- **[확인]** 필드 삭제·의미 변경·`sections` 순서나 개수 변경은 이 문서를 먼저 고친 PR로만 한다. 서버는 5단계 모양이 아닌 레슨을 게시하지 않는다.
- **[확인]** 내용이 같은 레슨은 `content_sha256`이 같다. 생성 지시문이 바뀌면 `version.generator`가 바뀐다(`LESSON_VERSION`).
- **[확인]** 연습 문항의 `practice.version`은 채점 계약이 생기면 답안과 함께 보내 `version_mismatch`를 판정하는 데 쓴다.

## 웹 `readLesson` 대조

**[확인]** 2026-12-10 `apps/web/src/_pages/lesson/model/lesson.ts` 기준. 지금 `readLesson()`은 입력이 없고 `LessonResult`(`ready`+`LessonView` 또는 상태)를 돌려준다.

**입력.** [확인] 연결 이슈에서 `readLesson(token, projectId, lessonId)`로 바꾼다. Overview `readProject(token, projectId)`처럼 token·UUID·`lesson_id` 형식을 먼저 확인하고 `cache: "no-store"`로 호출한다.
`LessonPage`가 이미 가진 세션 token과 route `projectId`·`lessonId`가 입력이다. `from`은 `lessonReturn`에만 쓰고 요청에 넣지 않는다.

**출력.** 200 본문과 `LessonView`의 대응:

| 응답 | `LessonView` | 차이 |
| --- | --- | --- |
| `title` | `title` | 같음(출처는 `LessonDraft.concept`의 `Concept.title`) |
| `version.lesson` | `version` | 웹 주석이 "per-lesson id는 추측"이라 한 값이다. 버전 ID로 확정한다. |
| `snapshot_sha` | `snapshotSha` | 이름만 camelCase |
| `minutes` | `minutes` | 같음 |
| `sections[]` (`step`·`body`·`references`) | `sections[]` | 같음. `lessonSteps`가 5단계 순서·빈 본문·`parseReference`를 다시 검사해 어긋나면 `partial` |
| `progress.stage`·`needs_reverification` | `progress.stage`·`needsReverification` | 이름만 camelCase |
| `practice.version`·`questions` | `practice.version`·`questions` | 같음(`QuestionView` 그대로) |
| `practice.grading = "unsupported"` | 없음 | [확인] 2026-12-10 `LessonView.practice`에 `results`가 없고 `onSubmit`을 넘기지 않는다. 웹 `QuestionResult.unsupported`(#56 AI 채점 표시)와는 다른 뜻이라 쓰지 않는다. |
| `freshness` (`state`·`changed`·`needs_review`) | `freshness` (`state`·`changed`·`needsReview`) | [확인] 2026-12-10 이름만 camelCase. `state=stale`이면 내용과 stale 표시(바뀐 파일 목록 포함)를 함께 보인다. 숙련도는 자동으로 되돌리지 않는다([#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)). 내용 없는 `stale` 상태는 없앴다 |
| `lesson_id`·`project_id`·`version.generator`·`content_sha256` | 없음 | 웹은 요청 값과 일치하는지만 확인하고 버린다. 불일치는 `error` |

**오류 → `LessonResult.kind`.** 위 오류 표의 "웹 상태" 열이다. `loading`은 응답 전 화면 상태이고 `not-connected`는 route가 열리기 전(설정 없음)에만 쓴다.
`partial`은 서버가 아니라 `lessonSteps`가 200 본문의 모양 불일치로 정한다. 모르는 상태·본문·네트워크 오류는 `error`이며 401로 해석하지 않는다(#404와 같다).

## 남은 결정

**[확인]** 2026-12-10 아래 항목은 모두 [#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)으로 정해졌다.

- `lesson_id`는 레슨 단위, 응답은 현재 게시 버전.
- `title`은 `LessonDraft.concept`의 개념 이름(`Concept.title`)에서 만든다.
- stale 레슨은 내용과 stale 표시를 함께 보인다.
- 생성 전·한도 대기 레슨은 v1에서 404.
- 구현 담당: 서버 route wook10, 웹 cfcromn.
- 실제 사용자 데이터는 #287 후속과 #101·#99 결정 뒤에만 쓴다. 그 전에는 합성 fixture만 쓴다.
