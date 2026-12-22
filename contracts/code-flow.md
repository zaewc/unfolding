# 코드 흐름 읽기 계약

> **[확인]** 2026-12-10 #437. 기능 상세·코드 흐름 화면(#272)이 읽을 `GET /projects/{project_id}/features/{feature_id}/flow`의 요청·응답·오류 계약이며 v1로 승인됐다([#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)). 본문의 [확인] 규칙은 이 승인이 근거다. 서버 route는 `crates/app/src/code_flow.rs`(#272 서버 부분)이고, 저장 형식 때문에 v1과 다르게 채우는 값은 아래 "저장 형식과 다른 값" 절에 있다([#272 소유자 답변](https://github.com/zaewc/unfolding/issues/272#issuecomment-7724279136)).
> **[확인]** 2026-12-10 근거: 소비자 `apps/web/src/_pages/feature-detail/model/feature.ts`(`readFeatureDetail`)·`flow.ts`(`FeatureFlow`),
> 상태 문구 `apps/web/src/widgets/feature-detail-state/model/feature.ts`, #43 검증 결과 `crates/domain/src/analysis/interpretation/feature.rs`,
> 근거 수준 `crates/domain/src/analysis/review.rs`(`EvidenceLevel`), 오류 타입 `crates/app/src/error.rs`, 접근 판정 [GitHub 연결 계약](github-projects.md) #287 절.
> 범위: 게시된 snapshot의 기능 하나와 흐름 단계·코드 참조·근거 상태 읽기. 쓰기·재분석 요청·레슨 본문은 범위 밖이다(레슨 #435, 학습 경로 #436).
> **[확인]** 2026-12-15 서버 route 구현 담당은 cfcromn이다([#272 소유자 답변](https://github.com/zaewc/unfolding/issues/272#issuecomment-7719239989)). 흐름은 기능 후보의 `detail.flow`(#502)이고 `analysis_candidates` 저장은 #500 PR B다. 웹 타입 정렬도 cfcromn이며 route 병합 뒤에만 실제 호출로 바꾼다([#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)). 그때까지 웹은 합성 fixture만 쓴다.

## 요청

**[확인]** `GET /projects/{project_id}/features/{feature_id}/flow`, 세션 쿠키 인증, Origin 불필요한 읽기(#287과 같음).

| 입력 | 형식 | 규칙 |
| --- | --- | --- |
| `project_id` | UUID | 형식이 틀리면 invalid_request/400 |
| `feature_id` | `feature:<uuid>` | **[확인]** 2026-12-15 후보의 안정 ID다([#272 소유자 답변](https://github.com/zaewc/unfolding/issues/272#issuecomment-7719239989)). 콜론은 그대로 쓰거나 `%3A`로 인코딩하며 서버는 디코딩한 값으로 찾는다. 접두어가 없거나 UUID가 아니면 400이 아니라 not_found/404이고, 없는 ID·기술 후보·`insufficient` 기능·분석이 한 번도 끝나지 않은 경우와 같은 본문이다. 기능 ID는 snapshot마다 새로 발급하지 않고 같은 기능을 가리킨다([확인] 2026-12-10 기능 정체성 match는 #38 범위에 두며 아직 구현이 없다) |
| `snapshot` (query, 선택) | UUID | 없으면 Project의 최신 게시 snapshot. 있으면 그 snapshot을 그대로 돌려주고 새 버전으로 자동 전환하지 않는다 |

알 수 없는 query는 무시하지 않고 invalid_request/400이다. 요청 본문은 없다.

## 인증과 소유권 확인

**[확인]** 응답 전에 #287 `GET /projects/{project_id}`와 같은 순서를 모두 통과해야 한다. **[추론]** #287의 현재 접근 재확인(3)은 그 계약에서 CI 통과 전 미검증 동작으로 표시돼 있다. 하나라도 빠진 경로에서 흐름·발췌를 응답하지 않는다.

1. 세션 확인(없으면 401).
2. 한 트랜잭션에서 소유자·owner 멤버십으로 Project를 읽고 `generation`을 고정해 `guard_project`를 통과한다.
3. `owned_derived_project`(내부적으로 `verify_repository_within`과 `DERIVED_ACCESS_FRESH_SECS`, 5분)로 현재 접근을 다시 확인한다(`verify_repository`는 15분이라 쓰지 않는다, 저장된 판정이 provider 호출보다 먼저).
4. 그 Project의 snapshot과 기능만 조회한다. 다른 Project의 `feature_id`·`snapshot`은 존재 여부를 드러내지 않고 404다.
5. 발췌 복호화(#18 A안)는 1–4를 통과한 뒤에만 한다.

## 응답 200

**[확인]** `Cache-Control: no-store`. 필드 이름은 기존 계약처럼 snake_case다.

```json
{
  "contract_version": "code-flow/1",
  "project_id": "uuid",
  "feature_id": "uuid",
  "snapshot": { "snapshot_id": "uuid", "target_sha": "40자 hex", "branch": "main", "state": "current" },
  "feature": { "name": "주문 생성", "level": "partial" },
  "coverage": { "state": "partial", "omitted_steps": 1, "dropped_refs": 2, "scope": "기능 매퍼 입력 한도 안의 파일" },
  "steps": [
    {
      "step_id": "uuid", "order": 0, "kind": "step",
      "title": "요청 검증", "evidence": "confirmed",
      "refs": [
        { "commit_sha": "40자 hex", "path": "src/orders.ts", "blob_sha": "40자 hex",
          "start_line": 12, "end_line": 30, "symbol": "createOrder", "cites_declaration": true,
          "excerpt": "마스킹된 발췌 또는 null" }
      ],
      "target_id": "uuid",
      "role": null, "does": null, "inputs": [], "outputs": [], "edge_in": null,
      "branches": [], "module": null, "async_before": null, "loop": null, "stop_after": null
    },
    { "step_id": "uuid", "order": 1, "kind": "gap" }
  ]
}
```

### 필드 규칙

- **[확인]** `snapshot.state`: `current`(Project 최신 게시 snapshot) 또는 `stale`(요청한 snapshot이 최신이 아님). 한 응답의 모든 참조는 `target_sha` 한 SHA에 속한다(도메인 모델 규칙 1). `commit_sha`가 다르면 서버 버그이며 웹은 그 참조를 제외한다(`usableRefs`).
- **[확인]** `feature.level`: #43 `EvidenceLevel`의 `direct`·`partial`. `insufficient` 기능은 게시하지 않으므로 이 API는 404를 준다.
- **[확인]** `steps[].kind`: `step` 또는 `gap`. `gap`은 #43 `Feature.flow`의 `None`(근거가 없어 지운 단계)이며 `step_id`·`order` 외 필드가 없다. 웹은 gap 앞뒤를 이어진 흐름으로 그리지 않는다.
- **[확인]** `steps[].evidence`: 참조가 모두 `cites_declaration`이면 `confirmed`(정적 선언 확인), 아니면 `inferred`. `unresolved`는 서버가 보내지 않고 웹이 쓸 수 있는 참조가 없을 때 계산한다. **[확인]** 2026-12-10 `feature.rs`의 `FlowStep` 주석("단계 사이의 호출 관계는 확인하지 않는다")과 [저장소 분석 문서](../docs/architecture/repository-analysis.md) #43 절. `confirmed`는 호출 증명이 아니다.
- **[확인]** `refs`: 도메인 모델의 `CodeReference`(snapshot+path+blob SHA+범위)를 응답으로 옮긴 것이다. 비어 있지 않다. 줄 범위는 양끝 포함, 1부터. `symbol`은 nullable. `excerpt`는 #18 A안으로 암호화 저장된 참조 범위만, 마스킹된 상태로 준다. 저장 발췌가 없거나 삭제됐으면 `null`이며 웹은 파일·줄·SHA만 보인다.
- **[확인]** `coverage.state`: 버린 참조·gap·범위 밖 파일이 하나도 없으면 `complete`, 아니면 `partial`. `omitted_steps`는 gap 수, `dropped_refs`는 #43 `Feature.dropped`, `scope`는 서버의 정적 문구다(저장소 글자 없음).
- **[미결정]** `role`·`does`·`inputs`·`outputs`·`edge_in`·`branches`·`module`·`async_before`·`loop`·`stop_after`·`target_id`는 #43 매퍼가 아직 만들지 않는다(웹 `flow.ts`의 "richer field" 추정). 생성 단계가 생길 때까지 `null` 또는 빈 배열이며, `target_id`는 `step_id`와 같은 값이다. 웹은 `edge_in`이 없으면 추적을 그 단계에서 멈춘다(`tracePath`).
- **[확인]** `title`·`does`·`feature.name` 등 글은 모델이 저장소에서 만든 untrusted 텍스트다. 웹은 텍스트로만 렌더링하고 HTML·링크로 해석하지 않는다.

### 저장 형식과 다른 값

**[확인]** 2026-12-15 #502는 기능 후보 `detail`에 단계마다 `{step, evidence:[{path, blob_sha, lines}]}`와 근거 없는 단계의 `null`을 둔다(`crates/domain/src/analysis/candidate_build.rs`의 `build`·`reference`). `symbol`·단계 ID·발췌는 저장하지 않고 snapshot에는 branch가 없다(`crates/adapters/migrations/20261210130000_create_analysis_snapshots.sql`).

**[확인]** 2026-12-22 #554부터 참조마다 `cites_declaration`, 기능에 `dropped`를 저장하고(`candidate_build.rs`), route는 `evidence`·`refs[].cites_declaration`·`coverage`를 v1 규칙대로 저장값에서 읽는다(`crates/app/src/code_flow.rs`). 그 전에 저장한 행에는 두 필드가 없어 `false`와 `0`으로 읽으므로 `evidence`는 `inferred`이고 `coverage.state`는 gap만으로 정해진다. 근거: [#272 소유자 답변](https://github.com/zaewc/unfolding/issues/272#issuecomment-7724279136)(2026-12-15 "계약 차이 답변")의 2·5번.

**[확인]** 2026-12-15 나머지는 아래처럼 채운다(같은 답변의 1·3·4·6번). `symbol`은 저장 누락이 아니라 현재 정책상 `null`이고, `excerpt`는 발췌 저장소가 생기기 전까지 `null`이다. 웹 타입(#480, `apps/web/src/_pages/feature-detail/model/flow.ts`)은 단계 ID가 이미 `string`이라 바뀌지 않는다.

| 필드 | v1 규칙 | 지금 값 |
| --- | --- | --- |
| `step_id`·`target_id` | UUID | `"<feature_id>/<order>"` 문자열. 같은 snapshot 안에서 안정 |
| `refs[].symbol`·`excerpt` | 저장값 | `null`·`null` |
| `snapshot.branch` | snapshot의 branch | Project의 `selected_branch` |

## 오류

**[확인]** 공통 `ApiError` 본문(README 공통 오류 응답)을 쓰며 의미는 #287·#404와 같다.

| 상태 | code | 조건 | 웹 상태 |
| --- | --- | --- | --- |
| 400 | invalid_request | `project_id`·query 형식 오류, 알 수 없는 query(`feature_id` 형식 오류는 404) | 404와 같음 |
| 401 | unauthorized | 세션 없음·무효 | `/`로 redirect |
| 403 | forbidden | Project `suspended`·`disconnected`, 설치·저장소 차단, Integration 비활성, 5분 지난 사용자 검증, 현재 접근에서 저장소 빠짐(내용 없음) | `revoked` |
| 404 | not_found | 없는·다른 사용자의·`deleted` Project, 형식이 틀린 `feature_id`, 그 Project에 없는 기능·snapshot, 기술 후보 ID, `insufficient` 기능, 분석이 한 번도 끝나지 않은 기능(한도 대기는 429)(같은 본문) | `not-found` |
| 429 | budget_exceeded | 이 기능의 흐름 분석이 한도로 대기 중이고 게시된 결과가 없음 | `limit` |
| 503 | deletion_pending | Project `deleting` | `deleting` |
| 503 | provider_unavailable | GitHub·토큰 provider 응답 없음. rate limit만 `Retry-After: 60` | `error`(재시도) |
| 500 | internal_error | DB·복호화 실패 | `error` |

**[확인]** 저장된 판정(스냅샷 만료·차단)은 provider 호출 전에 내리므로 GitHub 장애 중에도 403이 503에 가려지지 않는다(#287과 같음).
**[확인]** 2026-12-10 분석이 아직 한 번도 끝나지 않은 기능(한도가 아닌 대기)은 v1에서 404다. 레슨의 생성 전 처리와 같다([#54 소유자 승인](https://github.com/zaewc/unfolding/issues/54#issuecomment-7575697999)).

## 보안·로그

- **[확인]** 소유권 확인(위 1–4)을 통과하지 않은 응답에는 흐름·참조·발췌를 넣지 않는다. 403·404·503 본문은 공통 오류뿐이다.
- **[확인]** 서버 로그·trace·오류 본문에 발췌·`title`·`does`·`symbol`·기능 이름을 쓰지 않는다. 기록은 ID·개수·상태 코드·request_id까지다(#43 `Reference`·`Feature`의 `Debug` 규칙과 같음).
- **[확인]** 연결 해제·권한 회수·Project 삭제 뒤에는 저장 발췌를 응답하지 않는다(#18 A안 표 '코드 발췌'). 캐시하지 않는다(`no-store`).

## 버전 관리

- **[확인]** `contract_version`은 `code-flow/<major>`다. 필드 추가는 같은 major에서 하고, 웹은 모르는 필드를 무시한다. 필드 제거·의미 변경·enum 값 추가는 major를 올린다.
- **[확인]** 웹은 `contract_version`이 모르는 major면 `error`로 보이고 흐름을 그리지 않는다.
- **[미결정]** OpenAPI·타입 생성기는 아직 없다(README). 그 전까지 Rust 응답 타입과 웹 `flow.ts`를 수동으로 맞추고, 구현 PR이 이 절과 대조 표를 갱신한다.

## 웹 소비자 대조 (`readFeatureDetail`)

**[확인]** 2026-12-10 현재 `readFeatureDetail()`은 인자가 없고 항상 `{ kind: "not-connected" }`를 돌려준다. 결과 타입은
`FeatureResult = { kind: FeatureDetailState("loading" 제외) } | { kind: "ready"; flow: FeatureFlow }`이다.

**입력** — **[확인]** 연결 시 `readFeatureDetail(token, projectId, featureId, snapshot?)`가 된다. `FeatureDetailPage`가 이미 가진 세션 쿠키·`params.projectId`·`params.featureId`·`searchParams.snapshot`을 그대로 쓴다. 토큰·UUID 검사는 #404의 `shared/api` helper(`isSessionToken`·`isUuid`)를 재사용한다.

**출력 상태**

| 응답 | `FeatureResult.kind` |
| --- | --- |
| 200, `steps` 비어 있음 | `ready` → 페이지가 `empty`로 보임(현재 코드) |
| 200, `snapshot.state=stale` | `stale` **[미결정]** 현재 비-ready 상태는 흐름을 함께 싣지 못한다. 흐름을 같이 보이려면 웹 타입 변경이 필요하다 |
| 200, `coverage.state=partial` | `partial` 또는 `ready` **[미결정]** 위와 같은 이유. 그 전까지 `ready`로 그리고 gap·제외 참조를 화면에서 표시한다 |
| 200, 그 외 | `ready` |
| 401 | 페이지 redirect(세션 상태 처리와 같음) |
| 403 / 503 deletion_pending / 429 | `revoked` / `deleting` / `limit` |
| 400·404 | `not-found` **[확인] 2026-12-10** 어느 경우인지 드러내지 않는 한 가지 문구다(미분석 기능 포함) |
| 503 provider_unavailable·500·네트워크 오류·모르는 본문·모르는 major | `error` |

**`FeatureFlow` 필드**

| 웹 필드 | 응답 필드 | 비고 |
| --- | --- | --- |
| `featureName` | `feature.name` | |
| `projectName` | 없음 | **[미결정]** #287 응답에도 저장소 이름이 없다. 이름 노출 범위 결정 전까지 웹이 빈 값 처리 |
| `branch` | `snapshot.branch` | |
| `snapshotId` | `snapshot.snapshot_id` | |
| `targetSha` | `snapshot.target_sha` | |
| `scope` | `coverage.scope` | |
| `steps` | `steps` (`kind`: `step`·`gap`, 순서 유지) | **[확인] 2026-12-10** gap은 `FlowGap`(`kind`·`id`)이다. 추적은 gap에서 멈추고, 연결선·이전/다음 이동이 gap을 건너지 않으며, 단계 번호에 세지 않는다 |
| `FlowStep.id` / `title` / `evidence` | `step_id` / `title` / `evidence` | |
| `FlowStep.role` | `role` | **[확인] 2026-12-10** 둘 다 nullable. 없으면 역할 표시를 뺀다 |
| `FlowStep.does` / `inputs` / `outputs` | `does` / `inputs` / `outputs` | **[확인] 2026-12-10** `does`는 둘 다 nullable. 없으면 "아직 분석되지 않았습니다"를 보인다 |
| `FlowStep.targetId` | `target_id` | |
| `FlowStep.module` | `module` (`{ name, lesson_id? }`) | |
| `FlowStep.edgeIn` | `edge_in` (`{ kind, label, evidence }`) | `kind`: call·return·data, `evidence`: confirmed·inferred·unresolved |
| `FlowStep.branches` / `asyncBefore` / `loop` / `stopAfter` | `branches` / `async_before` / `loop` / `stop_after` | |
| `SourceRef.commitSha` / `path` / `blobSha` | `commit_sha` / `path` / `blob_sha` | |
| `SourceRef.symbol` | `symbol` | **[확인] 2026-12-10** 둘 다 nullable. 없으면 표시를 뺀다 |
| `SourceRef.startLine` / `endLine` | `start_line` / `end_line` | |
| `SourceRef.excerpt` | `excerpt` | 둘 다 nullable |
| 없음 | `cites_declaration`, `feature.level`, `coverage.omitted_steps`·`dropped_refs` | 웹은 아직 쓰지 않는다. 근거 표시에 쓸 수 있다 |

## 구현 순서

**[확인]** (1) #43 결과·snapshot·기능 ID 영속화(#38 정체성 match 포함), (2) #287 후속 (1)의 guard 연결, (3) 이 route 구현과 계약 테스트, (4) 웹 `readFeatureDetail` 연결과 위 [미결정] 타입 변경. 실제 사용자 데이터 활성화는 #287 후속과 #101·#99 결정 뒤다.
