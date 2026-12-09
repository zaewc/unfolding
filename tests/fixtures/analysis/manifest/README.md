# Manifest·Lockfile 합성 fixture

> **[제안]** #36 의존성 파서의 입출력 계약과 사례. 실제 저장소가 아니라 직접 작성한 합성 파일이다.
> npm(`pnpm-lock.yaml` 6·9와 `yarn.lock` v1·Berry의 version 포함)·Go·Python(`requirements*.txt`·`pyproject.toml`·`Pipfile`)·Cargo(`Cargo.toml`·`Cargo.lock`) 파서는 `crates/domain/src/analysis/extraction/manifest.rs`에 있다. 이 fixture는 구현이 맞춰야 할 기대값이다.
> 입력 파일은 #35 inventory를 통과한 `include` 항목이라고 가정한다.

## 사례

`cases/<id>/`마다 입력 manifest·lockfile과 `expected.json`이 있다.

| id | 생태계 | 확인하는 것 |
| --- | --- | --- |
| `npm-lock-v3` | npm | runtime·dev·peer 구분, lock으로 resolved 채우기, peer는 lock에 없으면 `null` |
| `npm-workspace` | npm | workspace 멤버 여러 개, `*` 내부 참조는 `workspace`, lock 없음 |
| `yarn-lock-v1` | npm | `package-lock.json` 없이 `yarn.lock` v1의 `name@range` 키로 resolved 채우기, 스코프 패키지, lock에 없으면 `null` |
| `yarn-berry` | npm | `__metadata`가 있는 Berry `yarn.lock`, `name@npm:range` 서술자를 선언 범위와 맞추기, 여러 서술자 키, 스코프 패키지, workspace 멤버가 루트 lock 사용 |
| `pnpm-workspace` | npm | `pnpm-lock.yaml` v9의 `importers`로 멤버별 resolved 채우기, 피어 접미사 `(…)` 제거, `link:` 워크스페이스, 빈 importer, 여러 YAML 문서 |
| `cargo-workspace` | Cargo | `=` 정확 고정, path 의존성, dev 의존성, 범위 선언을 `Cargo.lock`의 레지스트리 버전으로 채우기 |
| `python-requirements` | Python | `==`만 resolved, 범위·무제약·git 의존성, `-r` 참조 미추적 |
| `python-pyproject` | Python | PEP 621 `dependencies`·`optional-dependencies`, PEP 735 그룹을 `dev`로, `include-group` 건너뛰기, 괄호·marker·extra·git URL |
| `python-pipfile` | Python | `packages`·`dev-packages`·사용자 정의 분류, `Pipfile.lock`의 같은 분류에서 대소문자 무시(PEP 503)로 resolved 채우기, git `ref`·path |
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
- npm `pnpm-lock.yaml`: lockfile 우선순위는 `package-lock.json`, `pnpm-lock.yaml`, `yarn.lock` 순이다. 같은 디렉터리나 상위 디렉터리의 `pnpm-lock.yaml` 중 `importers`에 이 manifest 디렉터리의 상대 경로(같은 디렉터리면 `.`)가 있는 가장 가까운 것만 쓴다. pnpm workspace는 `pnpm-workspace.yaml`로 선언하므로 `workspaces` 필드를 보지 않는다.
  - lockfileVersion `6.x`·`9.x`만 읽고, 그 밖의 버전은 `lockfile_not_supported`다. YAML 전체가 아니라 pnpm이 쓰는 블록 형태(importer 2칸, 섹션 4칸, 이름 6칸, `version:` 8칸)만 줄 단위로 읽는다. v6 단일 프로젝트의 최상위 `dependencies` 등은 importer `.`로 본다 **[추론]**.
  - `dependencies`·`devDependencies`·`optionalDependencies`만 읽는다. `version`의 피어 접미사 `(…)`는 떼고, `link:`는 resolved에 쓰지 않는다. `peerDependencies`는 importer에 없어 `null`이다.
- Python `requirements*.txt`: 줄 끝 `\`로 이어진 줄을 합친 뒤 해석한다. `name @ url`(공백 선택)은 git·file URL만 받는다. `--hash`는 무시하고 다른 줄 단위 옵션과 `-e` editable 설치는 `unrecognized_entry`로 남긴다. 이 규칙은 이 파서의 동작이며 pip 동작과 다를 수 있다 **[추론]**.
- Python `pyproject.toml`: 섹션 안에서는 이름순이다. lockfile(`poetry.lock`·`uv.lock`)은 읽지 않아 `resolved`는 정확한 고정에서만 채우고, 두 lockfile은 `lockfile_not_supported`로 남긴다.
  - PEP 621 `[project]`의 `dependencies`·`optional-dependencies.<extra>`는 `runtime`이다(npm `optionalDependencies`와 같은 규칙). 문자열은 `requirements*.txt`와 같은 해석을 쓰고 `==`만 resolved다.
  - `dynamic`에 `dependencies`·`optional-dependencies`가 있으면 빌드 백엔드가 채우는 값이라 실행하지 않고 `directive_not_applied`(`project.dynamic.<key>`)로 남긴다.
  - PEP 735 `[dependency-groups]`의 각 그룹은 `dev`다 **[제안]**. `{include-group = "x"}`는 그 그룹을 따로 읽으므로 건너뛴다.
  - Poetry `[tool.poetry.dependencies]`는 `runtime`, `[tool.poetry.group.<g>.dependencies]`와 `[tool.poetry.dev-dependencies]`는 `dev`다. 주 의존성의 `python` 키는 Python 버전 제약으로 보고 내지 않는다 **[추론]**.
  - Poetry 값: 문자열은 registry, 표는 Cargo와 같은 `git`·`path`·`version` 규칙이다. `url` 의존성과 여러 제약 배열은 `unrecognized_entry`다. 연산자 없는 버전(`1.2.3`)과 `==1.2.3`만 resolved다.
  - PEP 621과 Poetry 표가 함께 있으면 둘 다 낸다. 같은 이름이 두 번 나올 수 있다 **[제안]**.
- Python `Pipfile`: `[packages]`는 `runtime`, `[dev-packages]`와 사용자 정의 분류(`[docs]` 등)는 `dev`다 **[제안]**. `[[source]]`·`[requires]`·`[scripts]`·`[pipenv]`는 의존성이 아니다. 분류 순서는 `packages`, `dev-packages`, 나머지(이름순)이고 분류 안에서는 이름순이다.
  - 값: 문자열은 registry(`"*"`도 그대로 `declared`), 표는 `git`(ref 키는 `ref`, `declared`는 `version` 없으면 `@<ref>`)·`path`·`version` 순으로 본다. `file` URL과 `version` 없는 표는 `unrecognized_entry`다.
  - `resolved`(registry만): 같은 디렉터리 `Pipfile.lock`의 대응 분류(`packages`→`default`, `dev-packages`→`develop`, 사용자 정의는 같은 이름)에서 이름을 PEP 503 정규화로 비교해 `==x`의 `x`를 쓴다. lock이 없거나 항목이 없으면 `==` 고정만 쓴다.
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
- **[미결정]** `python-pyproject`·`python-pipfile`·`pnpm-workspace`와 단위 테스트도 로컬 실행을 못 했으므로 CI 통과 전까지 확인되지 않았다.
- lockfileVersion 6·9가 아닌 pnpm lockfile, Poetry·uv lockfile과 v1·Berry가 아닌 `yarn.lock`은 `lockfile_not_supported`로 남긴다.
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
- **[확인]** Yarn Berry(2+) 형식: 공식 문서 페이지(<https://yarnpkg.com/features/lockfile>, <https://yarnpkg.com/advanced/lockfile>)는 2026-12-09에도 404였다. 대신 Yarn 저장소 자체의 lockfile <https://raw.githubusercontent.com/yarnpkg/berry/master/yarn.lock> 앞부분을 2026-12-09에 확인했다: 주석 헤더, 최상위 `__metadata:`(`version: 10`, `cacheKey: 10`), 큰따옴표로 감싼 키에 `name@npm:range` 서술자를 `, `로 묶음(스코프 패키지 포함), 두 칸 들여쓴 따옴표 없는 `version: x.y.z`, `resolution`·`checksum`·`languageName`·`linkType` 필드, 네 칸 들여쓴 `dependencies` 값의 `npm:` 접두사.
- **[미결정]** 위에서 읽은 부분에는 따옴표 없는 키, `@workspace:`·`patch:` 항목이 없었다. fixture의 workspace 항목(`0.0.0-use.local`)은 추론이다 **[추론]**. 파서는 `__metadata:` 줄이 있으면 Berry로 보고, 서술자를 그대로 넣고 `npm:` 서술자는 `name@range`로도 넣는다. 그래서 `package.json`의 선언 `^1.3.0`은 `name@npm:^1.3.0`과, `npm:other@^2` 같은 별칭 선언은 서술자 그대로 맞춰진다. 어느 쪽도 아니면 `lockfile_not_supported`다.

## pyproject 근거

- **[확인]** 2026-12-09 공식 문서 <https://packaging.python.org/en/latest/specifications/pyproject-toml/>: `dependencies`는 dependency specifier 문자열 배열, `optional-dependencies`는 extra 이름 → 문자열 배열 표, `dynamic`으로 빌드 백엔드에 맡길 수 있다.
- **[확인]** 2026-12-09 <https://packaging.python.org/en/latest/specifications/dependency-groups/>: 그룹 값은 문자열과 표의 목록이고, 표는 키가 `include-group` 하나뿐인 include만 정의된다.
- **[확인]** 2026-12-09 Poetry 문서(2.5) <https://python-poetry.org/docs/dependency-specification/>, <https://python-poetry.org/docs/managing-dependencies/>: `[tool.poetry.dependencies]`·`[tool.poetry.group.<name>.dependencies]`, 연산자 없는 `1.2.3`은 정확한 버전, `^`·`~`·와일드카드·부등식, 표 키 `version`·`git`(`branch`·`tag`·`rev`)·`path`·`url`, 여러 제약은 표 배열, Poetry 2.0부터 `project.dependencies`와 함께 쓸 수 있다.
- **[미결정]** 위 Poetry 페이지에는 `[tool.poetry.dev-dependencies]`(구 형식)와 주 의존성의 `python` 키 설명이 없다. 파서는 둘 다 일반적인 Poetry 1.x 사용 형태로 보고 처리한다 **[추론]**.

## Pipfile 근거

- **[확인]** 2026-12-09 pipenv 문서 <https://pipenv.pypa.io/en/latest/pipfile.html>, <https://pipenv.pypa.io/en/latest/specifiers.html>: `[[source]]`·`[packages]`·`[dev-packages]`·`[requires]`·`[scripts]`·`[pipenv]`와 사용자 정의 분류(`[docs]` 등), 값 형식(`"*"`, PEP 440 지정자, 표 키 `version`·`extras`·`markers`·`index`·`git`+`ref`·`editable`·`path`·`file`), `Pipfile.lock`은 JSON이고 `_meta`·`default`·`develop`·사용자 정의 분류(같은 이름), 항목의 `"version": "==x"`.
- **[확인]** 같은 문서의 `package_name_case` 설정 설명에 따라 lock 키 대소문자는 보장되지 않는다. 그래서 PEP 503 정규화로 비교한다.
- **[미결정]** 문서에 없는 것: git 의존성의 lock 항목 형식, `Pipfile.lock`이 `Pipfile`과 같은 디렉터리라는 명시 문장. 파서는 같은 디렉터리 lock만 쓰고 git·path의 resolved는 채우지 않는다 **[추론]**.

## pnpm-lock.yaml 근거

- **[확인]** 이 저장소 루트의 pnpm이 만든 `pnpm-lock.yaml`(lockfileVersion `'9.0'`)에서 확인했다 (2026-12-09): `---`로 이어진 두 YAML 문서(첫 문서는 pnpm 자체의 `packageManagerDependencies`), `importers:` 아래 두 칸 들여쓴 멤버 경로(`.`, `apps/web`), 네 칸 `dependencies`·`devDependencies`, 여섯 칸 이름(스코프 패키지는 작은따옴표), 여덟 칸 `specifier`·`version`, 피어 접미사가 붙은 `version: 16.4.6(...)`, 값이 비면 `configDependencies: {}`처럼 한 줄.
- **[미결정]** pnpm은 lockfile 형식을 공식 문서로 정의하지 않는다(확인하지 못함). v6 단일 프로젝트 형식, 빈 importer의 `path: {}` 표기, `link:` 값은 위 파일에 없어 pnpm 동작에 대한 추론이다 **[추론]**.
- 새 YAML 의존성을 추가하지 않고 줄 단위로 읽는다. 블록 형태가 다르면 해당 버전을 채우지 못할 뿐 잘못된 버전을 만들지는 않는다 **[추론]**.
