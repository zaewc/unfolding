# 기준선 유실·강제 push·브랜치 변경 fixture

> **[제안]** #64 증분 분석의 예외 처리 판단 계약(baseline-decision-v1)과 합성 사례.
> 재분석 연동은 아직 없다. 이 fixture는 판단 함수가 맞춰야 할 기대값이다.
> 실제 저장소 대신 SHA와 상태 값을 직접 넣는다.

## 입력

- `project_id`, `branch_before`, `branch_after`
- `baseline_sha`, `target_sha`: 기준선과 새 대상 commit
- `baseline_snapshot_exists`: 기준선 commit의 분석 스냅샷 존재 여부
- `is_ancestor`: 기준선이 대상 commit의 조상인지
- `compare_commit_count`: 기준선부터 대상까지 commit 수. 조상이 아니면 `null`
- `pipeline_version_baseline`: 기준선을 만든 파이프라인 버전. 현재 값은 `config.pipeline_version_current`

## 출력

- `decision`:
  - `incremental`: 기준선 스냅샷에서 변경분만 분석
  - `full_reanalysis`: 전체 재분석
  - `noop`: 같은 commit이라 할 일이 없음
- `reason`: 판단 사유 하나.
- `reuse_blob_cache`: 전체 재분석에서도 blob 단위 캐시를 쓸 수 있는지. 파이프라인 버전이 바뀌면 `false`다.

## 판단 순서

1. `target_sha == baseline_sha`이면 `noop`.
2. 파이프라인 버전이 다르면 `full_reanalysis`(`pipeline_version_changed`), 캐시 재사용 없음.
3. 추적 브랜치가 바뀌었으면 `full_reanalysis`(`branch_changed`).
4. 기준선 스냅샷이 없으면 `full_reanalysis`(`baseline_snapshot_missing`).
5. 기준선이 조상이 아니면 `full_reanalysis`(`baseline_not_ancestor`). 강제 push가 여기에 해당한다.
6. commit 수가 한도를 넘으면 `full_reanalysis`(`compare_limit_exceeded`).
7. 나머지는 `incremental`(`ancestor_within_limit`).

## 사례

| id | 상황 | 기대 |
| --- | --- | --- |
| `ancestor-small-push` | 조상, 한도 이내 | incremental |
| `force-push-non-ancestor` | 강제 push로 기준선이 조상이 아님 | full, blob 캐시 사용 |
| `compare-limit-exceeded` | commit 800개 차이 | full, blob 캐시 사용 |
| `baseline-snapshot-missing` | 스냅샷 유실 | full, blob 캐시 사용 |
| `branch-switched` | main에서 feature로 전환 | full, blob 캐시 사용 |
| `pipeline-version-changed` | 파이프라인 버전 변경 | full, 캐시 없음 |
| `same-sha-noop` | 같은 commit | noop |

## 검증 상태

- **[추론]** 이 fixture를 소비하는 테스트는 아직 없다. 재분석 연동 전에 판단 함수와 함께 연결한다.
- `compare_commit_limit` 500은 [제안]이다. 실제 한도는 벤치마크 후 정한다.
- 판단 순서는 이 fixture 기준의 제안이다. 순서가 바뀌면 사례의 사유가 달라지므로 함께 갱신한다.
