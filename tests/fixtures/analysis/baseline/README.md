# 기준선 유실·강제 push·브랜치 변경 fixture

> **[제안]** #64 증분 분석의 예외 처리 판단 계약(baseline-decision-v2)과 합성 사례.
> `decision::decide`의 단위 테스트가 이 파일을 읽어 기대값과 비교한다.
> 실제 저장소 대신 SHA와 상태 값을 직접 넣는다.
> v2(#606, 2026-12-25): 대상이 기준선보다 뒤처진 경우를 추가했다.

## 입력

- `project_id`, `branch_before`, `branch_after`
- `baseline_sha`, `target_sha`: 기준선과 새 대상 commit
- `baseline_snapshot_exists`: 기준선 commit의 분석 스냅샷 존재 여부
- `is_ancestor`: 기준선이 대상 commit의 조상인지(대상이 앞섬)
- `target_is_ancestor`: 대상이 기준선의 조상인지(대상이 뒤처짐)
- `target_is_branch_head`: 대상이 branch의 지금 head인지. `target_is_ancestor`일 때만 쓴다. **[제안]** 호출자가 head를 읽지 못하면 판단하지 않고 재시도한다(zaewc, #606 2026-12-24).
- `compare_commit_count`: 기준선부터 대상까지 commit 수. 조상이 아니면 `null`
- `pipeline_version_baseline`: 기준선을 만든 파이프라인 버전. 현재 값은 `config.pipeline_version_current`

## 출력

- `decision`:
  - `incremental`: 기준선 스냅샷에서 변경분만 분석
  - `full_reanalysis`: 전체 재분석
  - `noop`: 할 일이 없음(같은 commit, 또는 늦게 끝난 오래된 job)
- `reason`: 판단 사유 하나.
- `reuse_blob_cache`: 전체 재분석에서도 blob 단위 캐시를 쓸 수 있는지. 파이프라인 버전이 바뀌면 `false`다.

## 판단 순서

1. `target_sha == baseline_sha`이면 `noop`(`same_sha`).
2. 같은 branch에서 대상이 기준선의 조상이면(뒤처짐). 기준선 스냅샷 유무와 파이프라인 버전보다 먼저 본다:
   - 대상이 branch head가 아니면 `noop`(`target_behind_baseline`). 늦게 끝난 오래된 job이다.
   - head면 `full_reanalysis`(`branch_rewound`). force push로 되돌린 branch다. 캐시 재사용은 파이프라인 버전이 같을 때만.
   - 먼저 보는 이유: 오래된 commit은 head일 때만 다시 게시해야 한다. 스냅샷이 없거나 버전이 바뀌어도 head가 아니면 게시하지 않는다. 버전 변경은 사유가 아니라 캐시 재사용 여부로 반영한다.
3. 파이프라인 버전이 다르면 `full_reanalysis`(`pipeline_version_changed`), 캐시 재사용 없음.
4. 추적 브랜치가 바뀌었으면 `full_reanalysis`(`branch_changed`).
5. 기준선 스냅샷이 없으면 `full_reanalysis`(`baseline_snapshot_missing`).
6. 기준선이 조상이 아니면 `full_reanalysis`(`baseline_not_ancestor`). 강제 push가 여기에 해당한다.
7. commit 수가 한도를 넘으면 `full_reanalysis`(`compare_limit_exceeded`).
8. 나머지는 `incremental`(`ancestor_within_limit`).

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
| `late-older-job-noop` | 대상이 기준선보다 뒤처졌고 head가 아님 | noop |
| `branch-rewound-to-target` | 대상이 뒤처졌고 head임(되돌린 branch) | full, blob 캐시 사용 |
| `branch-rewound-pipeline-changed` | 되돌린 branch + 파이프라인 버전 변경 | full, 캐시 없음 |
| `behind-without-baseline-snapshot` | 뒤처졌고 head가 아님, 기준선 스냅샷 없음 | noop |
| `branch-rewound-without-snapshot` | 되돌린 branch, 기준선 스냅샷 없음 | full, blob 캐시 사용 |
| `behind-on-another-branch` | 다른 branch의 뒤처진 commit | full(`branch_changed`), blob 캐시 사용 |
| `ancestor-unknown-count` | 조상인데 commit 수를 모름 | full(`compare_limit_exceeded`), blob 캐시 사용 |

## 검증 상태

- `crates/domain/src/analysis/incremental/decision.rs`의 `fixture_cases_match_expected`가 모든 사례를 확인한다.
- `compare_commit_limit` 500은 [제안]이다. 실제 한도는 벤치마크 후 정한다.
- 판단 순서는 이 fixture 기준의 제안이다. 순서가 바뀌면 사례의 사유가 달라지므로 함께 갱신한다.
- **[제안]** 뒤처짐 판단(2번)은 zaewc 제안(#606 댓글, 2026-12-24)을 따른다. head를 읽지 못할 때의 재시도는 호출자 몫이고 아직 구현되지 않았다. 증분 job이 `target_is_ancestor`·`target_is_branch_head`를 채우는 것은 #606 다음 PR이다.
