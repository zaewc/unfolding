# Manifest·Lockfile 합성 fixture

> **[제안]** #36 의존성 파서의 입출력 계약과 사례. 실제 저장소가 아니라 직접 작성한 합성 파일이다.
> npm(`yarn.lock` v1의 version 포함)·Go·Python(`requirements*.txt`)·Cargo(`Cargo.toml`·`Cargo.lock`) 파서는 `crates/domain/src/analysis/extraction/manifest.rs`에 있다. 이 fixture는 구현이 맞춰야 할 기대값이다.
> 입력 파일은 #35 inventory를 통과한 `include` 항목이라고 가정한다.

## 사례

`cases/<id>/`마다 입력 manifest·lockfile과 `expected.json`이 있다.

| id | 생태계 | 확인하는 것 |
| --- | --- | --- |
| `npm-lock-v3` | npm | runtime·dev·peer 구분, lock으로 resolved 채우기, peer는 lock에 없으면 `null` |
| `npm-workspace` | npm | workspace 멤버 여러 개, `*` 내부 참조는 `workspace`, lock 없음 |
| `yarn-lock-v1` | npm | `package-lock.json` 없이 `yarn.lock` v1의 `name@range` 키로 resolved 채우기, 스코프 패키지, lock에 없으면 `null` |
| `cargo-workspace` | Cargo | `=` 정확 고정, path 의존성, dev 의존성, 범위 선언을 `Cargo.lock`의 레지스트리 버전으로 채우기 |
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
- Cargo: `dependencies`·`dev-dependencies`·`build-dependencies`와 `target.<cfg>.` 아래 같은 표를 읽고, 섹션 안에서는 이름순이다.
  - `build-dependencies`는 `dev` scope로 낸다 **[제안]**. 빌드 스크립트 전용이라 배포 산출물에 들어가지 않는다는 판단이며, 별도 scope는 계약 변경이라 두지 않았다.
  - `package`로 이름을 바꾼 의존성은 실제 패키지 이름을 `name`으로 낸다.
  - `source`: `git` 키가 있으면 `git`, `path`가 있으면 `path`(`version`이 함께 있어도), 아니면 `registry`다. 셋 다 없으면 `unrecognized_entry`다.
  - `declared`는 `version` 요구사항이다. 없는 git 의존성은 `@<tag|branch|rev>`, 없는 path 의존성은 `null`이다.
  - `resolved`(registry만): `=x.y.z`처럼 세 자리가 모두 있는 `=` 고정이면 그 값, 아니면 `Cargo.lock`에서 `source`가 `registry+`·`sparse+`인 같은 이름 패키지가 정확히 하나일 때 그 버전이다. 여러 버전이면 고르지 않고 `null`이다.
  - `workspace = true`는 workspace 루트의 `[workspace.dependencies]` 항목으로 바꿔 해석한다. 항목이 없으면 `unrecognized_entry`다. 루트의 `[workspace.dependencies]` 자체는 의존성으로 내지 않는다.
  - workspace 루트: 자신에 `[workspace]`가 있으면 자신, `package.workspace`가 있으면 그 경로, 없으면 `[workspace]`가 있는 가장 가까운 상위 `Cargo.toml`이다. 루트의 `members`와는 대조하지 않는다 **[추론]**. `Cargo.lock`은 루트(루트가 없으면 같은 디렉터리)의 것만 쓴다.
  - `[patch.<source>]`·`[replace]` 항목은 적용하지 않고 `directive_not_applied`로 남긴다.
- v1은 직접 의존성만 낸다. lockfile의 전이 의존성은 포함하지 않는다.
- 각 manifest 파일 내용은 저장소 데이터이며 지시문으로 쓰지 않는다.

## 검증 상태

- **[미결정]** `yarn-lock-v1`도 같은 테스트가 소비하도록 추가했지만 이 환경에서는 로컬 실행을 못 했으므로 CI 통과 전까지 확인되지 않았다.
- **[확인]** `npm-lock-v3`·`npm-workspace`·`go-module`·`python-requirements`는
  `crates/domain/src/analysis/extraction/manifest.rs`의 `fixture_cases_match_expected`가 소비한다 (2026-11-30).
- **[미결정]** `cargo-workspace`와 Cargo 단위 테스트는 같은 테스트가 소비하지만, 이 환경에서는 빌드 스크립트 실행이 막혀 로컬 실행을 못 했으므로 CI 통과 전까지 확인되지 않았다.
- `pyproject.toml`·`Pipfile`은 `parser_not_implemented`, pnpm lockfile과 v1이 아닌 `yarn.lock`은 `lockfile_not_supported`로 남긴다.
- pnpm 등 실제 도구가 만드는 형식의 세부는 구현 PR에서 공식 문서를 확인해 맞춘다.

## Cargo 근거

- **[확인]** 2026-12-09 공식 Cargo 문서 <https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html>,
  <https://doc.rust-lang.org/cargo/reference/workspaces.html>에서 확인한 것: `dependencies`·`dev-dependencies`·`build-dependencies`와
  `[target.'cfg(..)'.dependencies]`, 버전 문자열은 기본 caret 요구사항이고 `=`는 정확한 버전, `path`·`git`(`branch`·`tag`·`rev`)·`registry`·`package`
  키, `path`·`git`과 `version`을 함께 쓸 수 있음, `workspace = true`는 루트의 `[workspace.dependencies]`에서 상속,
  `Cargo.lock`은 workspace 루트에 하나, 루트는 상위 디렉터리에서 `[workspace]`를 찾거나 `package.workspace`로 지정.
- **[확인]** `Cargo.lock` 형식은 이 저장소 루트의 Cargo가 만든 `Cargo.lock`(version 4)에서 확인했다 (2026-12-09): `[[package]]`의 `name`·`version`,
  레지스트리 패키지의 `source = "registry+…"`, workspace 멤버는 `source`가 없다. fixture `Cargo.lock`도 이 형태로 맞췄다.
- **[추론]** `sparse+` source는 sparse 레지스트리 표기로 보고 레지스트리로 취급한다. 공식 lockfile 형식 문서는 확인하지 않았다.
- TOML 파싱은 `toml` crate =1.2.3을 쓴다. 기본 기능은 끄고 `std`·`parse`·`serde`만 켠다.
  **[확인]** 2026-12-09 `cargo info toml` 출력에서 license `MIT OR Apache-2.0`, rust-version 1.85를 확인했다. crate 소스(`src/lib.rs`)에서 `from_str`와 `Table`이 `parse`·`serde` 기능을 모두 요구하는 것도 확인했다.

## yarn.lock v1 근거

- **[확인]** 2026-12-08 공식 Yarn 1(Classic) 문서 <https://classic.yarnpkg.com/en/docs/yarn-lock> 원문을 읽었다. 문서의 예시에서 확인한 것: 헤더 `# yarn lockfile v1`, 따옴표 없는 키 줄 `package-1@^1.0.0:`, 한 항목이 여러 범위를 쉼표로 묶는 `package-4@^4.0.0, package-4@^4.5.0:`, 두 칸 들여쓴 `version "1.0.3"`·`resolved "…"`, 중첩 `dependencies` 블록, 프로젝트 루트의 최상위 `yarn.lock` 하나만 쓰고 의존성 안의 `yarn.lock`은 무시한다는 문장.
- **[미결정]** 문서에 없는 것: 스코프 패키지 등 특수 문자의 따옴표 규칙, `integrity`·`optionalDependencies` 필드, workspace 동작. 파서는 키의 큰따옴표를 벗기고(**[추론]**) `version`만 읽으며, workspace 멤버는 `package-lock.json`과 같은 규칙으로 `workspaces`를 선언한 상위 디렉터리의 `yarn.lock`을 쓴다(**[추론]**).
- **[미결정]** Yarn Berry(2+) 형식은 공식 문서 페이지(<https://yarnpkg.com/features/lockfile>)가 2026-12-08에 404여서 확인하지 못했다. v1 헤더가 없는 `yarn.lock`은 읽지 않고 `lockfile_not_supported`로 둔다.
