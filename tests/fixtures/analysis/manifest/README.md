# Manifest·Lockfile 합성 fixture

> **[제안]** #36 의존성 파서의 입출력 계약과 사례. 실제 저장소가 아니라 직접 작성한 합성 파일이다.
> npm(`yarn.lock` v1의 version 포함)·Go·Python(`requirements*.txt`) 파서는 `crates/domain/src/analysis/extraction/manifest.rs`에 있고, Cargo는 후속 작업이다. 이 fixture는 구현이 맞춰야 할 기대값이다.
> 입력 파일은 #35 inventory를 통과한 `include` 항목이라고 가정한다.

## 사례

`cases/<id>/`마다 입력 manifest·lockfile과 `expected.json`이 있다.

| id | 생태계 | 확인하는 것 |
| --- | --- | --- |
| `npm-lock-v3` | npm | runtime·dev·peer 구분, lock으로 resolved 채우기, peer는 lock에 없으면 `null` |
| `npm-workspace` | npm | workspace 멤버 여러 개, `*` 내부 참조는 `workspace`, lock 없음 |
| `yarn-lock-v1` | npm | `package-lock.json` 없이 `yarn.lock` v1의 `name@range` 키로 resolved 채우기, 스코프 패키지, lock에 없으면 `null` |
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

- **[미결정]** `yarn-lock-v1`도 같은 테스트가 소비하도록 추가했지만 이 환경에서는 로컬 실행을 못 했으므로 CI 통과 전까지 확인되지 않았다.
- **[확인]** `npm-lock-v3`·`npm-workspace`·`go-module`·`python-requirements`는
  `crates/domain/src/analysis/extraction/manifest.rs`의 `fixture_cases_match_expected`가 소비한다 (2026-11-30).
- **[미결정]** `cargo-workspace`는 TOML 파서 선택(새 의존성 여부)과 함께 후속 PR에서 연결한다.
- 연결 전까지 `Cargo.toml`·`pyproject.toml`·`Pipfile`은 `parser_not_implemented`, pnpm lockfile과 v1이 아닌 `yarn.lock`은 `lockfile_not_supported`로 남긴다.
- Cargo.lock·pnpm 등 실제 도구가 만드는 형식의 세부는 구현 PR에서 공식 문서를 확인해 맞춘다. 이 fixture의 lockfile은 최소 형태다.

## yarn.lock v1 근거

- **[확인]** 2026-12-08 공식 Yarn 1(Classic) 문서 <https://classic.yarnpkg.com/en/docs/yarn-lock> 원문을 읽었다. 문서의 예시에서 확인한 것: 헤더 `# yarn lockfile v1`, 따옴표 없는 키 줄 `package-1@^1.0.0:`, 한 항목이 여러 범위를 쉼표로 묶는 `package-4@^4.0.0, package-4@^4.5.0:`, 두 칸 들여쓴 `version "1.0.3"`·`resolved "…"`, 중첩 `dependencies` 블록, 프로젝트 루트의 최상위 `yarn.lock` 하나만 쓰고 의존성 안의 `yarn.lock`은 무시한다는 문장.
- **[미결정]** 문서에 없는 것: 스코프 패키지 등 특수 문자의 따옴표 규칙, `integrity`·`optionalDependencies` 필드, workspace 동작. 파서는 키의 큰따옴표를 벗기고(**[추론]**) `version`만 읽으며, workspace 멤버는 `package-lock.json`과 같은 규칙으로 `workspaces`를 선언한 상위 디렉터리의 `yarn.lock`을 쓴다(**[추론]**).
- **[미결정]** Yarn Berry(2+) 형식은 공식 문서 페이지(<https://yarnpkg.com/features/lockfile>)가 2026-12-08에 404여서 확인하지 못했다. v1 헤더가 없는 `yarn.lock`은 읽지 않고 `lockfile_not_supported`로 둔다.
