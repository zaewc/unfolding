# 심볼·import 그래프 fixture

> **[제안]** #37 심볼·import 추출과 모듈 그래프의 정확도 기대값(graph-v1)과 합성 프로젝트 3종.
> 추출기(`crates/adapters/src/analysis/syntax.rs`, tree-sitter)와 해석기(`crates/domain/src/analysis/extraction/graph.rs`)가 이 기대값을 맞춘다.
> 실제 저장소 코드가 아니라 직접 작성한 최소 파일이다.

## 프로젝트

| 디렉터리 | 확인하는 것 |
| --- | --- |
| `ts/` | 상대 경로 import, `index.ts` 해석, re-export, 외부 패키지 분리, 동적 `import()`, 역방향 인덱스 |
| `python/` | `from . import x`(서브모듈), `from .x import y`, `import pkg.mod` |
| `rust/` | `mod` 선언, `use crate::`, `pub` 여부 |

## 출력 계약 (graph-v1)

- `edges`: `from`(파일), `line`, `to`(해석된 파일), `kind`, `symbols`.
  - `kind`: `static`(일반 import), `reexport`, `dynamic`, `module`(Python 모듈 import, Rust `mod`), `symbol`(이름을 지정한 import).
- `external`: 프로젝트 밖 패키지. 그래프 간선이 아니다.
- `symbols`: 파일, 이름, 종류, 줄, export 여부.
- `reverse_index`: 대상 파일을 import하는 파일 목록. TS 프로젝트에만 둔다.

## 규칙

- 경로는 프로젝트 루트 기준이다. 확장자와 `index.ts` 해석은 TS 규칙을 따른다.
- 해석되지 않은 상대 경로는 `edges`에 넣지 않고 unsupported로 기록한다. 조용히 버리지 않는다.
- 동적 `import()`는 간선으로 기록하되 `kind`를 `dynamic`으로 구분한다.
- 그래프는 정적 import 관계이며 런타임 실행 경로를 증명하지 않는다.

## 검증 상태

- **[확인]** `analysis::syntax::tests::fixture_graphs_match_expected`가 세 프로젝트의 `edges`·`external`·`symbols`를 비교하고 `unsupported`가 비어 있는지 확인한다. 기대값에 `reverse_index`가 있는 TS 프로젝트는 키 집합과 각 목록도 비교한다 (2026-12-04, [CI](https://github.com/zaewc/unfolding/actions/runs/47348487453)). 배열 순서는 계약이 아니다.
- v1은 TS/JS, Python, Rust 최소 형태만 다룬다. 실제 빌드 설정(tsconfig paths, Cargo workspace, Python 패키지 구조)은 후속 사례로 추가한다.
- tree-sitter 의존성은 #114 합의(2026-12-04)에 따라 adapters에만 둔다. fixture 자체는 파서와 무관한 기대값이다.
