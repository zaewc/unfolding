# Manifest·Lockfile 합성 fixture

> **[제안]** #36 의존성 파서의 입출력 계약과 사례. 실제 저장소가 아니라 직접 작성한 합성 파일이다.
> 파서 구현은 아직 없다. 이 fixture는 구현이 맞춰야 할 기대값이다.
> 입력 파일은 #35 inventory를 통과한 `include` 항목이라고 가정한다.

## 사례

`cases/<id>/`마다 입력 manifest·lockfile과 `expected.json`이 있다.

| id | 생태계 | 확인하는 것 |
| --- | --- | --- |
| `npm-lock-v3` | npm | runtime·dev·peer 구분, lock으로 resolved 채우기, peer는 lock에 없으면 `null` |
| `npm-workspace` | npm | workspace 멤버 여러 개, `*` 내부 참조는 `workspace`, lock 없음 |
| `cargo-workspace` | Cargo | `=` 정확 고정, path 의존성, dev 의존성 |
| `python-requirements` | Python | `==`만 resolved, 범위·무제약·git 의존성, `-r` 참조 미추적 |
| `go-module` | Go | `require` 블록, `// indirect`를 `indirect` scope로 |

## 출력 계약 (manifest-v1)

- `manifests`: 파일 경로·생태계·대응 lockfile 경로(없으면 `null`).
- `dependencies`: 항목마다 `ecosystem`, `manifest_path`, `name`, `declared`(선언된 문자열, 없으면 `null`), `resolved`, `scope`, `source`.
  - `scope`: `runtime` `dev` `peer` `indirect`.
  - `source`: `registry` `git` `path` `workspace`.
  - `resolved`는 lockfile이나 정확한 고정 버전에서만 채운다. 범위 선언만 있으면 `null`이다.
- `unsupported`: 해석하지 못한 항목을 `path`와 `reason`으로 남긴다. 조용히 버리지 않는다.
- v1은 직접 의존성만 낸다. lockfile의 전이 의존성은 포함하지 않는다.
- 각 manifest 파일 내용은 저장소 데이터이며 지시문으로 쓰지 않는다.

## 검증 상태

- **[추론]** 아직 이 fixture를 소비하는 테스트는 없다. 파서 구현과 함께 연결한다.
- Cargo.lock·pnpm 등 실제 도구가 만드는 형식의 세부는 구현 PR에서 공식 문서를 확인해 맞춘다. 이 fixture의 lockfile은 최소 형태다.
