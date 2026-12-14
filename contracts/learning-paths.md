# 학습 경로 읽기 계약

> **[확인]** 2026-12-10 #436 프로젝트 하나의 기능 경로·기술 경로, 모듈 순서, 개념 키 기준 진척, 모듈 양방향 링크를 읽는 `GET /projects/{project_id}/learning-paths` 계약이며 v1로 승인됐다([#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)). 본문의 [확인] 규칙은 이 승인이 근거다.
> **[확인]** 2026-12-10 서버 구현은 #434의 `crates/app/src/learning_paths.rs`(route, [#481](https://github.com/zaewc/unfolding/pull/481))와 `crates/adapters/src/learning_paths.rs`(저장, [#479](https://github.com/zaewc/unfolding/pull/479))이며 두 PR은 CI `rust` job 통과 뒤 병합됐다. 진척 기록은 [레슨 진척 기록 계약](lesson-progress.md)이다.
> **[확인]** 2026-12-10 모양의 근거는 도메인 `crates/domain/src/learning/path.rs`(#328), `progress.rs`(#328 `path_progress`·`module_links`, #427 `completed_concepts`), `mastery.rs`(`LessonProgress`)와 웹 소비자 `apps/web/src/_pages/project-overview/model/view.ts`·`overview.ts`다.
> **[확인]** 2026-12-10 오류 의미는 [GitHub 연결 계약](github-projects.md)의 #287 `GET /projects/{project_id}` 절과 웹 #404(403 revoked, 503 deletion_pending)를 그대로 따른다.
> **[확인]** 2026-12-10 저장은 #434가 맡고, 서버 route는 cfcromn이 #434와 함께 구현한다. 웹 타입 정렬도 cfcromn이며 route 병합 뒤에만 실제 호출로 바꾼다([#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)). 실데이터 사용은 #287 후속과 #99/#101 게이트 전까지 막는다.

## 요청

**[확인]** `GET /projects/{project_id}/learning-paths`. 세션 쿠키 인증, 본문·쿼리 없음, Origin 불필요한 읽기(#287과 같음).
`project_id`는 UUID다. 경로 하나만 읽는 endpoint는 두지 않는다. 화면(#54)이 프로젝트의 모든 경로와 하나의 완료 집합을 함께 쓰기 때문이다.

## 인증과 소유 확인

**[확인]** 응답 전에 #287 조회와 같은 확인을 모두 통과해야 한다. 확인 없이 경로·진척 일부라도 내보내는 경로는 없다.

1. 세션 사용자의 owner 멤버십으로 Project를 읽고, active면 읽은 `generation`으로 `guard_project`(공유 잠금)를 통과한다.
2. `owned_derived_project`(`verify_repository_within`과 `DERIVED_ACCESS_FRESH_SECS`)로 현재 접근(5분 이내 사용자 접근 스냅샷, 설치 저장소 목록, 차단 없음)을 다시 확인한다.
3. 경로·진척은 같은 트랜잭션에서 그 Project와 세션 사용자 것만 읽는다. **[확인]** 2026-12-10 도메인 진척은 프로젝트 하나의 완료 집합만 받고 다른 프로젝트의 진척을 섞지 않는다(`crates/domain/src/learning/progress.rs` 모듈 주석, `docs/architecture/domain-model.md` 불변 조건 4).

**[확인]** 응답 헤더는 `Cache-Control: no-store`다. 서버 캐시를 두면 #379 무효화 목록에 추가한다.

## 응답 (200)

**[확인]** 필드 이름은 기존 API처럼 snake_case다.

```json
{
  "contract_version": 1,
  "project_id": "3f2b…",
  "generation": 4,
  "snapshot_id": "snap_…",
  "target_sha": "9c1e…(40자)",
  "paths": [
    {
      "kind": "feature",
      "subject": "login",
      "catalog_version": 1,
      "modules": [
        {
          "concept": "react.state",
          "role": "prerequisite",
          "prerequisites": [],
          "links": { "features": ["login"], "technologies": ["react"] }
        },
        {
          "concept": "react.effects",
          "role": "evidenced",
          "prerequisites": ["react.state"],
          "links": { "features": ["login"], "technologies": ["react"] }
        }
      ]
    },
    {
      "kind": "technology",
      "subject": "react",
      "catalog_version": 1,
      "modules": [ … ]
    }
  ],
  "progress": {
    "completed_concepts": ["react.state"],
    "needs_reverification": []
  }
}
```

| 필드 | 의미 | 근거 |
| --- | --- | --- |
| `contract_version` | 이 응답 모양의 정수 버전. 아래 버전 관리 절 | [확인] |
| `project_id`, `generation` | 요청 Project와 guard에 고정한 generation. #287 응답과 같은 값 | [확인] #287 |
| `snapshot_id`, `target_sha` | 경로를 만든 분석 snapshot의 ID(UUID 문자열, 예시의 `snap_…`는 자리표시)와 그 SHA. 게시된 분석이 없으면 둘 다 `null`이고 `paths`는 `[]` | [확인] |
| `paths[].kind` | `feature` 또는 `technology` | [확인] `FeaturePath`·`TechnologyPath` |
| `paths[].subject` | 기능 경로는 `feature_id`, 기술 경로는 `technology` 키 | [확인] path.rs |
| `paths[].catalog_version` | 경로를 만든 개념 카탈로그 버전 | [확인] path.rs |
| `paths[].modules` | 선수 먼저 순서로 정렬된 모듈. 배열 순서가 학습 순서이며 클라이언트는 다시 정렬하지 않는다 | [확인] `feature_path`·`technology_path` |
| `modules[].concept` | 모듈의 안정 키(개념 ID). 기능·기술 경로가 같은 값을 공유한다 | [확인] `PathModule.concept` |
| `modules[].role` | `evidenced`·`prerequisite`·`owned` | [확인] `ModuleRole` snake_case |
| `modules[].prerequisites` | 카탈로그의 직접 선수 개념. 모두 같은 경로에서 앞에 온다 | [확인] `PathModule.prerequisites` |
| `modules[].links` | 이 개념을 포함한 기능 ID·기술 키(각각 정렬·중복 제거). 모듈 양방향 링크 | [확인] `module_links` |
| `progress.completed_concepts` | 이 사용자·프로젝트에서 어떤 레슨 버전이든 한 번 검증한 개념 키(정렬) | [확인] #427 `completed_concepts` |
| `progress.needs_reverification` | 완료했지만 현재 레슨 버전은 아직 검증하지 않은 개념 키(정렬). 완료 집합에서 빠지지 않는다 | [확인] `LessonProgress::needs_reverification`, #434 수락 기준 |

**[확인]** 경로별 `completed`·`total`·`next`는 보내지 않는다. 서버 값을 따로 보내면 두 계산이 어긋날 수 있다.
**[확인]** 2026-12-10 `path_progress`는 `modules`와 완료 집합만으로 결정되고 웹 `pathProgress`(`apps/web/src/_pages/project-overview/model/view.ts`)가 같은 규칙을 구현한다.

**[확인]** `PathModule.evidence`, `TechnologyPath.evidence`(CodeReference 식별자·`경로:줄`)와 레슨·코드 발췌 본문은 보내지 않는다.
근거와 코드 위치는 코드 흐름 계약(#437)과 레슨 계약(#435)이 맡고, 이 응답은 파일 경로도 노출하지 않는다.

**[확인]** 순서 규칙: `paths`는 기능 경로 먼저, 같은 종류 안에서는 `subject` 오름차순이다. 같은 응답의 모든 `links` 값은 `paths`에 있는 `subject`만 가리킨다.

## 오류

**[확인]** 2026-12-10 공통 `ApiError` 본문(code·message·action·retryable·request_id, `crates/app/src/error.rs`)을 쓴다. 상태 의미는 #287과 같다.

| 상태 / code | 조건 |
| --- | --- |
| 400 `invalid_request` | `project_id`가 UUID가 아님 |
| 401 `unauthorized` | 세션 없음·무효 |
| 404 `not_found` | 없는 Project, 다른 사용자의 Project, `deleted` Project. 세 경우 같은 본문이라 존재 여부를 구분할 수 없다 |
| 403 `forbidden` | 소유자의 Project가 `suspended`·`disconnected`, 저장된 설치·저장소 차단, Integration 비활성, 5분이 지난 사용자 접근 스냅샷, 현재 설치 목록에 저장소 없음. 내용 없는 응답, 웹은 재인증을 안내한다 |
| 503 `deletion_pending` | Project가 `deleting`. retryable |
| 503 `provider_unavailable` | GitHub·토큰 provider가 응답하지 않음. rate limit만 `Retry-After: 60`. 저장된 판정(스냅샷 만료 등)은 provider 호출 전이라 장애 중에도 403이다 |
| 500 `internal_error` | DB 실패 |

**[확인]** 오류 응답에는 경로·진척 필드가 하나도 없다. 경로가 아직 없는 것은 오류가 아니라 200의 빈 `paths`다.

## 보안과 로그

- **[확인]** 소유 확인(위 1–2)이 끝나기 전에는 경로·진척 저장소를 읽지 않는다.
- **[확인]** 로그에는 request_id, 상태, 오류 code만 남긴다. 레슨 본문·코드 발췌·근거 참조는 로그에 남기지 않는다(#434 보안 항목).
- **[확인]** 진척은 사용자 데이터라 Project 삭제·연결 해제 때 함께 지운다(#434). 삭제 중에는 503 `deletion_pending`이고 부분 응답을 내지 않는다.

## 버전 관리

**[확인]** `contract_version`은 정수다. 필드 추가는 버전을 올리지 않으며 클라이언트는 모르는 필드를 무시한다.
필드 제거, 의미·타입 변경, enum 값 추가(`kind`·`role`)는 버전을 올린다. 웹 어댑터는 모르는 버전이나 enum 값을 받으면 그 응답을 쓰지 않고 `unavailable`로 보이도록 만든다(#404 `fetchProject`의 엄격한 본문 검사와 같은 방식).
**[확인]** 2026-12-10 호환되지 않는 변경을 경로 버전(`/v2/...`)으로 나눌지는 첫 호환 불가 변경 때 정한다([#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)). OpenAPI 생성기는 [API 계약 위치](README.md)의 미결정 항목이다.

## 웹 소비자 대조

**[확인]** 2026-12-10 대상은 `readProjectOverview()`(현재 항상 `not-connected`)가 돌려줄 `ProjectOverviewView`의 학습 경로 입력과 그것을 쓰는 `OverviewContent.tsx`·`pathProgress`다.

| 웹 입력 (`view.ts`) | 이 계약 | 비고 |
| --- | --- | --- |
| `LearningPath.kind` | `paths[].kind` | 같은 값 |
| `LearningPath.subject` | `paths[].subject` | 같은 값. 웹은 Atlas 노드 ID로도 쓴다 |
| `LearningPath.modules` | `paths[].modules` (순서 유지) | 같은 순서 |
| `PathModule.concept` | `modules[].concept` | 같은 값. Atlas 모듈 노드 ID와 같다 |
| `PathModule.role` | `modules[].role` | 같은 enum |
| `PathModule.prerequisites` | `modules[].prerequisites` | 같은 값 |
| `ProjectOverviewView.completed` | `progress.completed_concepts` | 이름만 다르다. 웹 어댑터가 옮긴다 |
| `ProjectOverviewView.project.id` | `project_id` | |
| `ProjectOverviewView.project.snapshotId`·`targetSha` | `snapshot_id`·`target_sha` | `null`이면 웹은 빈 경로 문구를 쓴다 |
| (없음) | `modules[].links` | 현재 웹은 쓰지 않는다. 경로 화면의 모듈 이동(#54)용이다 |
| (없음) | `progress.needs_reverification` | 현재 웹은 쓰지 않는다. 재검증 표시는 후속 UI에서 쓴다 |
| (없음) | `generation`, `catalog_version`, `contract_version` | 검증·버전 확인용이다 |

**[확인]** 2026-12-10 출력 쪽(`pathProgress`, `view.ts`·`OverviewContent.tsx`): 웹은 `modules`와 `completed_concepts`만으로 `completed`·`total`·`next`를 계산한다. 도메인 `path_progress`와 같은 규칙이라 서버 값이 필요 없다.

**[확인]** 2026-12-10 상태 대응은 #404의 `fetchProject`(`apps/web/src/_pages/project-overview/model/project.ts`)와 같고 이 계약도 그대로 쓴다: 400·404 → `not-found`, 401 → 로그인으로 이동, 403 → `revoked`, 503 `deletion_pending` → `deleting`, 그 밖의 상태·모르는 본문·네트워크 오류 → `unavailable`.

**[확인]** 2026-12-10 `ProjectOverviewView`의 나머지 입력은 이 계약 밖이다. `project.name`(#287 응답에 이름은 없다. `branch`는 #287 응답에서 온다), `coverage`, Atlas `nodes`·`edges`(경로 제목에 쓰는 기능·기술 이름 포함)는 분석·Atlas 읽기 계약(#476)이 정한다([#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)). 그 전까지 웹은 이름 대신 `subject`를 보인다(`OverviewContent.tsx`의 현재 대체 동작).
