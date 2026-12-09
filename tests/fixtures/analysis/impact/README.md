# 변경 영향 범위 fixture

> **[제안]** #62 영향 범위 분석의 입출력 계약(impact-set-v1)과 합성 사례.
> 영향 계산은 `crates/domain/src/analysis/incremental/impact.rs`의 순수 함수 `impact`이고, 이 fixture를 테스트가 소비한다.
> 사례는 필요한 필드만 가진 합성 graph를 쓴다. 실제 #37 graph는 `Graph::from_module_graph`로 같은 입력으로 바꾼다.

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
6. 참조 ID는 영향받은 모듈을 가리키는 것만 낸다. `possibly_impacted_unresolved` 모듈만 가리키는 참조는 내지 않는다(`partial`로 불완전함을 알린다).

구현이 정한 세부 **[제안]**:

- 판정은 파일(모듈) 단위다. #37 graph의 심볼에는 선언 줄만 있어 파일 안의 어느 심볼이 바뀌었는지 알 수 없으므로, 심볼 단위로 좁히지 않는다.
- `impacted_modules` 순서: 변경 → 직접 importer(`imports_changed`·`import_target_deleted`) → 전이 importer 단계 순서이고, 같은 단계 안에서는 경로순이다. 해석 못한 모듈은 맨 뒤다.
- 한 모듈이 바뀐 파일과 삭제된 파일을 모두 import하면 `imports_changed`를 쓴다. 삭제 파일 importer의 importer는 `transitive_import`다.
- 삭제된 파일은 `graph.modules`에 있어도 영향 집합에 넣지 않는다. `added`는 `changed`와 같이 다룬다.
- `project_wide_patterns`는 경로가 아니라 파일 이름에 맞춘다(`*`만 와일드카드). 그래서 `apps/web/package.json`도 프로젝트 전체 변경이다. 프로젝트 전체 변경이면 모든 모듈을 넣었으므로 `partial`은 `false`다.
- #37 graph의 `unsupported`는 이유와 상관없이 모두 "해석 못함"으로 본다.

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

- **[확인]** `impact.rs`의 `fixture_cases_match_expected`가 일곱 사례를 모두 비교하고 통과했다. 출처: [CI run 48206252497](https://github.com/zaewc/unfolding/actions/runs/48206252497) (2026-12-09).
- `project_wide_patterns`와 `partial` 처리는 [제안]이다. #63 stale 정책을 정할 때 함께 확정한다.
- 변경 파일 목록을 만드는 코드(baseline과 target 비교)와 기능·기술·레슨 참조를 `references`로 모으는 코드는 아직 없다. 실제 이벤트·job 연동은 M3 이후 통합 단계에서 한다. 이 fixture 통과를 통합 완료로 보지 않는다.
