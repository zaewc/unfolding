# push 이벤트 병합 fixture

> **[제안]** #61 추적 브랜치 push의 debounce 병합과 멱등 키 계약(push-merge-v1)과 합성 사례.
> 웹훅·Jobs 연동은 아직 없다. 이 fixture는 병합 함수가 맞춰야 할 기대값이다.
> 시간은 밀리초로 넣고, 실제 시계나 네트워크를 쓰지 않는다.

## 규칙

- **병합 단위**: 같은 project와 같은 branch의 push 이벤트.
- **debounce**: 마지막으로 병합된 이벤트부터 `debounce_ms` 안에 온 같은 branch 이벤트는 하나의 작업으로 묶는다. 묶인 작업의 대상은 가장 나중에 온 SHA다.
- **superseded_shas**: 같은 작업에서 덮어쓴 앞선 SHA. 강제 push로 사라진 commit도 여기에 든다. 분석 대상이 아니지만 기록은 남긴다.
- **멱등 키**: `project|sha|pipeline_version`. 같은 키의 작업이 이미 있으면 새 작업을 만들지 않는다.
- **pipeline_version**이 바뀌면 같은 SHA도 새 작업이다.

## 사례

| id | 상황 | 기대 |
| --- | --- | --- |
| `burst-same-branch-merges` | 12초 안에 push 3번 | 작업 1개, 최신 SHA, 앞선 2개는 superseded |
| `pushes-beyond-debounce-stay-separate` | 45초 간격 | 작업 2개 |
| `different-branches-not-merged` | 다른 branch | 작업 2개 |
| `duplicate-delivery-idempotent` | 같은 SHA 두 번 수신 | 작업 1개, 병합 이벤트 2건 |
| `force-push-in-window-keeps-latest` | 창 안에서 강제 push | 최신 SHA만, 이전 SHA는 superseded |
| `same-sha-new-pipeline-is-new-job` | 기존 키와 pipeline만 다름 | 새 작업 1개 |

## 검증 상태

- **[추론]** 이 fixture를 소비하는 테스트는 아직 없다. 병합 함수 구현 시 함께 연결한다.
- `debounce_ms` 30000은 [제안]이다. 실제 값은 Jobs 연동 후 정한다.
- 실제 Jobs 큐와 webhook 수신은 #26, #32 이후 연동하며, 이 fixture 통과를 연동 완료로 보지 않는다.
