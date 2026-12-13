# Analysis Review 계약

> **[제안]** 2026-12-13 #301 현재 게시 snapshot의 후보와 사용자 판정(override)을 읽는 `GET /projects/{project_id}/analysis-review` 계약이다. 쓰기 API는 후속이다. 구현은 `crates/app/src/analysis_review.rs`(route), `crates/adapters/src/analysis_review.rs`(저장), 규칙은 `crates/domain/src/analysis/review.rs`다.
> **[확인]** 2026-12-13 필드 이름(`targetId`·`seenName`·`intoId`)은 `apps/web/src/entities/analysis-review/model/review.ts`와 도메인 `review.rs`가 같다.
> **[미결정]** 후보 `id`의 발급·재사용 규칙은 #113(#114 #428 논의)의 결정을 기다린다. 이 API는 ID를 불투명 문자열(1-256자)로만 다룬다.
> **[제안]** 후보는 `analysis_candidates`(#428에서 승인된 형태)에서 읽는다. 후보를 만들고 안정 ID를 발급하는 단계는 #113·#43·#44 소유이고 이 계약 범위 밖이다. 웹 연결(`readAnalysisReview`)은 후속이다.

## 인증과 소유 확인

**[제안]** [학습 경로 읽기](learning-paths.md)와 같다. 세션 쿠키, `owned_project`(#287 owner 멤버십, `guard_project`, `verify_repository`) 뒤에 고정한 generation 아래에서 읽는다. 모든 응답(오류 포함)은 `Cache-Control: no-store`다.

## 읽기 (200)

```json
{
  "contract_version": 1,
  "project_id": "...",
  "generation": 3,
  "snapshot_id": "...",
  "target_sha": "...",
  "candidates": [{ "id": "f-login", "kind": "feature", "name": "로그인", "evidence": "direct", "references": 4 }],
  "overrides": [{ "targetId": "f-login", "seenName": "로그인", "decision": { "kind": "rename", "name": "계정 로그인" } }],
  "orphaned": []
}
```

| 필드 | 의미 |
| --- | --- |
| `snapshot_id`·`target_sha` | 현재 게시 snapshot. 게시가 없으면 둘 다 `null`이고 `candidates`는 비어 있다 |
| `candidates` | 게시 snapshot의 후보(`id` 바이트 순). `kind`는 `feature`·`technology`, `evidence`는 `direct`·`partial`·`insufficient` |
| `overrides` | 프로젝트의 모든 기록을 쓴 순서대로. 추가만 하고 지우지 않는다. 최신 판정 계산은 화면(`applyOverrides`)이 한다 |
| `orphaned` | 이 snapshot에서 대상이 없거나 병합 종류가 맞지 않아 적용되지 않는 기록. 지우지 않고 돌려준다 |

`decision.kind`는 `rename{name}`, `accept`, `merge{intoId}`, `hide`, `wrong{note}`, `restore`다.

## 쓰기

**[미결정]** 판정을 추가하는 `POST /projects/{project_id}/analysis-review/overrides`는 후속 PR에서 정의한다. 검증 규칙은 웹 `validateOverride`와 같은 도메인 `review::validate`를 쓴다. 이름·메모는 사용자 입력이라 길이를 제한하고 로그에 남기지 않으며, 프로젝트 삭제 시 함께 지운다(`ON DELETE CASCADE`).

## 오류

**[제안]** 공통 `ApiError` 본문과 [학습 경로 읽기](learning-paths.md)의 상태 의미를 따른다.

| 상태 / code | 조건 |
| --- | --- |
| 400 `invalid_request` | `project_id`가 UUID가 아님 |
| 401 `unauthorized` | 세션 없음·무효 |
| 403 `forbidden` | 정지·연결 해제·접근 스냅샷 만료 등 |
| 404 `not_found` | 없거나 다른 사용자의 Project, `deleted` Project(구분 불가) |
| 503 `deletion_pending` / `provider_unavailable` | 읽기 계약과 같음 |
