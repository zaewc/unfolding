# Manifest·Lockfile 합성 fixture

> **[제안]** #36 의존성 파서의 입출력 계약과 사례. 실제 저장소가 아니라 직접 작성한 합성 파일이다.
> npm·Go·Python(`requirements*.txt`) 파서는 `crates/domain/src/analysis/extraction/manifest.rs`에 있고, Cargo는 후속 작업이다. 이 fixture는 구현이 맞춰야 할 기대값이다.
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
- `unsupported`: 해석하지 못한 항목을 `path`와 `reason`, 필요 시 `detail`로 남긴다. 조용히 버리지 않는다.
  - `reason`: `parse_error` `include_not_followed` `unrecognized_entry` `directive_not_applied`(예: Go `replace`)
    `lockfile_not_supported` `parser_not_implemented`. manifest 없는 lockfile은 `unrecognized_entry`다.
- npm `workspace` 판정: 선언이 `workspace:`로 시작하거나, 이름이 입력에 있는 다른 `package.json`의 `name`과 같으면 `workspace`다.
- npm lockfile: 같은 디렉터리의 `package-lock.json`, 없으면 `workspaces`를 선언한 상위 디렉터리의 lockfile만 쓴다.
- Python `requirements*.txt`: 줄 끝 `\`로 이어진 줄을 합친 뒤 해석한다. `name @ url`(공백 선택)은 git·file URL만 받는다. `--hash`는 무시하고 다른 줄 단위 옵션과 `-e` editable 설치는 `unrecognized_entry`로 남긴다. 이 규칙은 이 파서의 동작이며 pip 동작과 다를 수 있다 **[추론]**.
- Go: `require`만 의존성으로 낸다. `exclude`·`retract`는 의존성을 추가하지 않아 무시한다.
- v1은 직접 의존성만 낸다. lockfile의 전이 의존성은 포함하지 않는다.
- 각 manifest 파일 내용은 저장소 데이터이며 지시문으로 쓰지 않는다.

## 검증 상태

- **[확인]** `npm-lock-v3`·`npm-workspace`·`go-module`·`python-requirements`는
  `crates/domain/src/analysis/extraction/manifest.rs`의 `fixture_cases_match_expected`가 소비한다 (2026-11-30).
- **[미결정]** `cargo-workspace`는 TOML 파서 선택(새 의존성 여부)과 함께 후속 PR에서 연결한다.
- 연결 전까지 `Cargo.toml`·`pyproject.toml`·`Pipfile`은 `parser_not_implemented`, pnpm·yarn lockfile은 `lockfile_not_supported`로 남긴다.
- Cargo.lock·pnpm 등 실제 도구가 만드는 형식의 세부는 구현 PR에서 공식 문서를 확인해 맞춘다. 이 fixture의 lockfile은 최소 형태다.
