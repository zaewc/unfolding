# 변경 영향 범위 fixture

> **[제안]** #62 영향 범위 분석의 입출력 계약(impact-set-v1)과 합성 사례.
> 영향 계산 함수는 아직 없다. 이 fixture는 구현이 맞춰야 할 기대값이다.
> 실제 #37 graph 대신 필요한 필드만 가진 합성 graph를 쓴다.

## 입력

- `graph.modules`: 모듈 경로 목록.
- `graph.edges`: `from`이 `to`를 import한다는 뜻의 forward edge. 역의존은 구현이 계산한다.
- `graph.unsupported`: 해석하지 못한 import. 영향을 단정할 수 없는 근거로 쓴다.
- `references`: 기능·기술·레슨이 가리키는 모듈 목록. 학습 콘텐츠 자체는 다루지 않고 ID만 본다.
- `changed`: 변경 파일과 종류(`modified`, `deleted`, `added`).

## 출력

- `project_wide`: 설정 파일처럼 프로젝트 전체에 영향을 주는 변경이면 `true`.
- `impacted_modules`: 경로와 사유. 사유는 `changed`, `imports_changed`, `transitive_import`, `import_target_deleted`, `possibly_impacted_unresolved`, `project_wide` 중 하나다.
- `deleted`: 삭제된 파일 목록(영향 집합 자체에는 넣지 않는다).
- `features`, `technologies`, `lessons`: 영향받는 참조 ID.
- `partial`: 해석 못한 import 때문에 결과가 불완전하면 `true`. 조용히 줄이지 않는다.

## 규칙

1. 변경 모듈은 `changed`로 포함한다.
2. 변경 모듈을 import하는 모듈을 역방향으로 따라가며 전이 폐쇄를 구한다. 사이클은 한 번만 방문한다.
3. 삭제된 파일을 import하던 모듈은 `import_target_deleted`로 포함한다.
4. `graph.unsupported`의 모듈은 변경과 무관해도 `possibly_impacted_unresolved`로 표시하고 `partial`을 `true`로 한다.
5. `project_wide_patterns`에 맞는 변경은 모든 모듈을 `project_wide`로 포함한다.
6. 참조 ID는 영향받은 모듈을 가리키는 것만 낸다.

## 사례

| id | 상황 | 확인 |
| --- | --- | --- |
| `leaf-change` | 역의존 없는 모듈 변경 | 자기 자신과 참조만 |
| `common-module-change` | 공통 모듈 변경 | 전이 폐쇄, 기능·기술·레슨 모두 |
| `cycle-terminates` | 순환 import | 무한 루프 없이 종료 |
| `deleted-file-breaks-importers` | 삭제 파일의 importer | 사유 `import_target_deleted` |
| `unresolved-dynamic-import-is-partial` | 해석 못한 동적 import | `partial: true` |
| `project-wide-manifest-change` | `package.json` 변경 | 전체 모듈 |
| `unreferenced-module-has-no-learning-impact` | 참조 없는 모듈 | 학습 영향 없음, 오류 아님 |

## 검증 상태

- **[추론]** 이 fixture를 소비하는 테스트는 아직 없다. 영향 계산 구현과 함께 연결한다.
- `project_wide_patterns`와 `partial` 처리는 [제안]이다. 구현 전에 #63 stale 정책과 맞춰 확정한다.
- 실제 #37 graph와 #43 학습 reference 인덱스 연결은 그 이슈들이 끝난 뒤 한다. 이 fixture 통과를 통합 완료로 보지 않는다.
