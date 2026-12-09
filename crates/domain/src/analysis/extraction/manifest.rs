//! #36 Manifest·lockfile 의존성 추출 (manifest-v1).
//!
//! 순수 함수만 둔다. 파일 시스템·네트워크를 쓰지 않고 분석 대상 코드를 실행하지 않는다.
//! 입력은 #35 inventory를 통과한 파일이며 내용은 데이터로만 다룬다.
//! 계약과 기대값은 `tests/fixtures/analysis/manifest/`에 있다.
//!
//! 지원: npm(`package.json`, `package-lock.json` v1–v3, `yarn.lock` v1의 version), Python(`requirements*.txt`), Go(`go.mod`),
//! Cargo(`Cargo.toml`, `Cargo.lock`, workspace 상속), Python `pyproject.toml`(PEP 621·735, Poetry),
//! `Pipfile`(`Pipfile.lock`), npm의 `pnpm-lock.yaml`(lockfileVersion 6·9).
//! `yarn.lock`은 v1과 Berry(v2+)를 읽는다. Poetry·uv lockfile, 다른 버전의 pnpm lockfile,
//! v1·Berry가 아닌 `yarn.lock`은 `unsupported`로 남긴다.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;

pub const CONTRACT_VERSION: &str = "manifest-v1";

/// inventory를 통과한 파일. `path`는 `/` 구분 저장소 상대 경로.
#[derive(Debug, Clone, Copy)]
pub struct SourceFile<'a> {
    pub path: &'a str,
    pub content: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Ecosystem {
    Npm,
    Go,
    Python,
    Cargo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Runtime,
    Dev,
    Peer,
    Indirect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DependencySource {
    Registry,
    Git,
    Path,
    Workspace,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Manifest {
    pub path: String,
    pub ecosystem: Ecosystem,
    pub lockfile: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Dependency {
    pub ecosystem: Ecosystem,
    pub manifest_path: String,
    pub name: String,
    pub declared: Option<String>,
    pub resolved: Option<String>,
    pub scope: Scope,
    pub source: DependencySource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnsupportedReason {
    ParseError,
    IncludeNotFollowed,
    UnrecognizedEntry,
    DirectiveNotApplied,
    LockfileNotSupported,
    ParserNotImplemented,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Unsupported {
    pub path: String,
    pub reason: UnsupportedReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Extraction {
    pub manifests: Vec<Manifest>,
    pub dependencies: Vec<Dependency>,
    pub unsupported: Vec<Unsupported>,
}

impl Extraction {
    fn skip(&mut self, path: &str, reason: UnsupportedReason, detail: Option<String>) {
        self.unsupported.push(Unsupported {
            path: path.to_owned(),
            reason,
            detail,
        });
    }
}

/// 입력 파일 하나를 한 번만 파싱해 둔 npm 상태.
struct Npm<'a> {
    files: &'a [SourceFile<'a>],
    /// 저장소 안 `package.json`의 `name`. 같은 이름 의존성은 `workspace`다.
    names: Vec<String>,
    /// `package-lock.json` 경로와 파싱 결과(실패면 `None`).
    locks: Vec<(&'a str, Option<Value>)>,
    /// v1·Berry 형식으로 읽은 `yarn.lock`: (경로, `name@range` → version). 둘 다 아니면 없다.
    yarn: Vec<(&'a str, HashMap<String, String>)>,
    /// lockfileVersion 6·9로 읽은 `pnpm-lock.yaml`. 다른 버전이면 없다.
    pnpm: Vec<(&'a str, PnpmLock)>,
    used_locks: HashSet<&'a str>,
}

/// `pnpm-lock.yaml`의 importer(워크스페이스 멤버 상대 경로, 루트는 `.`)와
/// (importer, 이름) → 잠긴 버전.
#[derive(Default)]
struct PnpmLock {
    importers: HashSet<String>,
    versions: HashMap<(String, String), String>,
}

/// 입력의 `Cargo.toml`·`Cargo.lock`을 한 번씩 파싱해 둔 상태.
struct Cargo<'a> {
    /// `Cargo.toml` 경로와 파싱 결과(실패면 `None`).
    manifests: Vec<(&'a str, Option<toml::Table>)>,
    /// `Cargo.lock` 경로와 이름 → 레지스트리 버전 목록(실패면 `None`).
    locks: Vec<(&'a str, Option<CargoVersions>)>,
    used_locks: HashSet<&'a str>,
}

/// 패키지 이름 → `Cargo.lock`에 있는 레지스트리 버전들.
type CargoVersions = HashMap<String, Vec<String>>;

/// 직접 의존성만 추출한다. 출력 순서는 입력 파일 순서를 따르고,
/// npm·Cargo 섹션 안에서는 이름순이다.
pub fn extract<'a>(files: &'a [SourceFile<'a>]) -> Extraction {
    let mut out = Extraction::default();
    let mut npm_state = Npm {
        files,
        names: files
            .iter()
            .filter(|f| file_name(f.path) == "package.json")
            .filter_map(|f| json(f.content)?.get("name")?.as_str().map(str::to_owned))
            .collect(),
        locks: files
            .iter()
            .filter(|f| file_name(f.path) == "package-lock.json")
            .map(|f| (f.path, json(f.content)))
            .collect(),
        yarn: files
            .iter()
            .filter(|f| file_name(f.path) == "yarn.lock")
            .filter_map(|f| yarn_lock(f.content).map(|y| (f.path, y)))
            .collect(),
        pnpm: files
            .iter()
            .filter(|f| file_name(f.path) == "pnpm-lock.yaml")
            .filter_map(|f| pnpm_lock(f.content).map(|l| (f.path, l)))
            .collect(),
        used_locks: HashSet::new(),
    };
    let mut cargo_state = Cargo {
        manifests: files
            .iter()
            .filter(|f| file_name(f.path) == "Cargo.toml")
            .map(|f| (f.path, f.content.parse::<toml::Table>().ok()))
            .collect(),
        locks: files
            .iter()
            .filter(|f| file_name(f.path) == "Cargo.lock")
            .map(|f| (f.path, cargo_lock(f.content)))
            .collect(),
        used_locks: HashSet::new(),
    };
    let pipfile_locks: Vec<(&str, Option<Value>)> = files
        .iter()
        .filter(|f| file_name(f.path) == "Pipfile.lock")
        .map(|f| (f.path, json(f.content)))
        .collect();
    let mut pipfile_used: HashSet<&str> = HashSet::new();
    for (path, parsed) in &npm_state.locks {
        if parsed.is_none() {
            out.skip(path, UnsupportedReason::ParseError, None);
        }
    }
    for (path, parsed) in &cargo_state.locks {
        if parsed.is_none() {
            out.skip(path, UnsupportedReason::ParseError, None);
        }
    }
    for (path, parsed) in &pipfile_locks {
        if parsed.is_none() {
            out.skip(path, UnsupportedReason::ParseError, None);
        }
    }
    for f in files {
        match file_name(f.path) {
            "package.json" => npm(f, &mut npm_state, &mut out),
            "go.mod" => go(f, &mut out),
            "Cargo.toml" => {
                if let Some(lock) = cargo(f, &cargo_state, &mut out) {
                    cargo_state.used_locks.insert(lock);
                }
            }
            "pyproject.toml" => pyproject(f, &mut out),
            "Pipfile" => {
                if let Some(lock) = pipfile(f, &pipfile_locks, &mut out) {
                    pipfile_used.insert(lock);
                }
            }
            n if n.starts_with("requirements") && n.ends_with(".txt") => python(f, &mut out),
            "pnpm-lock.yaml" if !npm_state.pnpm.iter().any(|(p, _)| *p == f.path) => {
                out.skip(f.path, UnsupportedReason::LockfileNotSupported, None)
            }
            "poetry.lock" | "uv.lock" => {
                out.skip(f.path, UnsupportedReason::LockfileNotSupported, None)
            }
            "yarn.lock" if !npm_state.yarn.iter().any(|(p, _)| *p == f.path) => {
                out.skip(f.path, UnsupportedReason::LockfileNotSupported, None)
            }
            _ => {}
        }
    }
    let npm_text_locks = npm_state.pnpm.iter().map(|(p, _)| p);
    for path in npm_text_locks.chain(npm_state.yarn.iter().map(|(p, _)| p)) {
        if !npm_state.used_locks.contains(path) {
            out.skip(
                path,
                UnsupportedReason::UnrecognizedEntry,
                Some("lockfile without manifest".to_owned()),
            );
        }
    }
    for (path, parsed) in &npm_state.locks {
        if parsed.is_some() && !npm_state.used_locks.contains(path) {
            out.skip(
                path,
                UnsupportedReason::UnrecognizedEntry,
                Some("lockfile without manifest".to_owned()),
            );
        }
    }
    for (path, parsed) in &cargo_state.locks {
        if parsed.is_some() && !cargo_state.used_locks.contains(path) {
            out.skip(
                path,
                UnsupportedReason::UnrecognizedEntry,
                Some("lockfile without manifest".to_owned()),
            );
        }
    }
    for (path, parsed) in &pipfile_locks {
        if parsed.is_some() && !pipfile_used.contains(path) {
            out.skip(
                path,
                UnsupportedReason::UnrecognizedEntry,
                Some("lockfile without manifest".to_owned()),
            );
        }
    }
    out
}

fn json(content: &str) -> Option<Value> {
    serde_json::from_str(content).ok()
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

// ---- npm ----

fn npm<'a>(f: &SourceFile<'a>, st: &mut Npm<'a>, out: &mut Extraction) {
    let Some(pkg) = json(f.content) else {
        out.skip(f.path, UnsupportedReason::ParseError, None);
        return;
    };
    let dir = dir_of(f.path);
    let lock = find_npm_lock(st, dir);
    if let Some(i) = lock {
        st.used_locks.insert(st.locks[i].0);
    }
    // lockfile 디렉터리 기준 이 manifest의 상대 경로 (workspace 멤버면 비어 있지 않다).
    let member = lock
        .map(|i| dir_of(st.locks[i].0))
        .map(|ld| {
            if ld.is_empty() {
                dir
            } else {
                dir.strip_prefix(ld)
                    .map_or(dir, |r| r.trim_start_matches('/'))
            }
        })
        .unwrap_or("");
    let lock_json = lock.and_then(|i| st.locks[i].1.as_ref());
    // package-lock.json, pnpm-lock.yaml, yarn.lock(v1·Berry) 순서로 하나만 쓴다. 가려진 lockfile도
    // manifest가 있는 lockfile이므로 "manifest 없는 lockfile"로 보고하지 않는다.
    let pnpm_found = find_pnpm_lock(st, dir);
    if let Some((i, _)) = &pnpm_found {
        st.used_locks.insert(st.pnpm[*i].0);
    }
    let paths: Vec<&str> = st.yarn.iter().map(|(p, _)| *p).collect();
    let found = find_lock(st.files, &paths, dir, "yarn.lock").map(|i| &st.yarn[i]);
    if let Some((path, _)) = found {
        st.used_locks.insert(*path);
    }
    let pnpm = match (&lock, &pnpm_found) {
        (None, Some((i, importer))) => Some((&st.pnpm[*i], importer.as_str())),
        _ => None,
    };
    let yarn = if lock.is_some() || pnpm.is_some() {
        None
    } else {
        found
    };
    out.manifests.push(Manifest {
        path: f.path.to_owned(),
        ecosystem: Ecosystem::Npm,
        lockfile: lock
            .map(|i| st.locks[i].0.to_owned())
            .or_else(|| pnpm.map(|((p, _), _)| (*p).to_owned()))
            .or_else(|| yarn.map(|(p, _)| (*p).to_owned())),
    });
    let own = pkg.get("name").and_then(Value::as_str);
    let sections = [
        ("dependencies", Scope::Runtime),
        ("optionalDependencies", Scope::Runtime),
        ("devDependencies", Scope::Dev),
        ("peerDependencies", Scope::Peer),
    ];
    for (section, scope) in sections {
        let Some(map) = pkg.get(section).and_then(Value::as_object) else {
            continue;
        };
        for (name, spec) in map {
            let source = spec
                .as_str()
                .and_then(|s| npm_source(name, s, own, &st.names));
            let (Some(spec), Some(source)) = (spec.as_str(), source) else {
                out.skip(
                    f.path,
                    UnsupportedReason::UnrecognizedEntry,
                    Some(format!("{section}.{name}")),
                );
                continue;
            };
            let resolved = match (lock_json, pnpm, yarn, source) {
                (_, _, _, s) if s != DependencySource::Registry => None,
                (Some(l), _, _, _) => npm_locked(l, member, name),
                (None, Some(((_, p), importer)), _, _) => p
                    .versions
                    .get(&(importer.to_owned(), name.clone()))
                    .cloned(),
                (None, None, Some((_, versions)), _) => {
                    versions.get(&format!("{name}@{spec}")).cloned()
                }
                _ => None,
            };
            out.dependencies.push(Dependency {
                ecosystem: Ecosystem::Npm,
                manifest_path: f.path.to_owned(),
                name: name.clone(),
                declared: Some(spec.to_owned()),
                resolved,
                scope,
                source,
            });
        }
    }
}

/// 같은 디렉터리의 `package-lock.json`, 없으면 `workspaces`를 선언한 상위
/// 디렉터리의 lockfile. 관계없는 상위 프로젝트의 lockfile은 쓰지 않는다.
fn find_npm_lock(st: &Npm, dir: &str) -> Option<usize> {
    let paths: Vec<&str> = st.locks.iter().map(|(p, _)| *p).collect();
    find_lock(st.files, &paths, dir, "package-lock.json")
}

/// `paths` 안에서 `dir`의 `name` lockfile, 없으면 `workspaces`를 선언한 상위 디렉터리의
/// lockfile의 위치를 돌려준다.
fn find_lock(files: &[SourceFile], paths: &[&str], dir: &str, name: &str) -> Option<usize> {
    let lock_at = |d: &str| {
        let want = join(d, name);
        paths.iter().position(|p| *p == want)
    };
    if let Some(i) = lock_at(dir) {
        return Some(i);
    }
    let mut d = dir;
    while !d.is_empty() {
        d = dir_of(d);
        let root = join(d, "package.json");
        let declares_workspaces = files
            .iter()
            .find(|f| f.path == root)
            .and_then(|f| json(f.content))
            .is_some_and(|v| v.get("workspaces").is_some());
        if declares_workspaces {
            return lock_at(d);
        }
    }
    None
}

/// `None`이면 출처를 판단할 수 없는 선언(예: tarball URL)이다.
fn npm_source(
    name: &str,
    spec: &str,
    own: Option<&str>,
    names: &[String],
) -> Option<DependencySource> {
    let in_repo = own != Some(name) && names.iter().any(|n| n == name);
    let source = if spec.starts_with("workspace:") || in_repo {
        DependencySource::Workspace
    } else if spec.starts_with("file:") || spec.starts_with("link:") {
        DependencySource::Path
    } else if ["git+", "git:", "github:", "gitlab:", "bitbucket:"]
        .iter()
        .any(|p| spec.starts_with(p))
        || github_shorthand(spec)
    {
        DependencySource::Git
    } else if spec.contains("://") {
        return None;
    } else {
        DependencySource::Registry
    };
    Some(source)
}

/// `owner/repo` 또는 `owner/repo#ref`.
fn github_shorthand(spec: &str) -> bool {
    let repo = spec.split('#').next().unwrap_or(spec);
    let valid = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    !spec.starts_with(['.', '/', '~', '@'])
        && repo
            .split_once('/')
            .is_some_and(|(o, r)| valid(o) && valid(r))
}

/// `yarn.lock`을 v1, 아니면 Berry(v2+) 형식으로 읽어 `name@range` → version 표를 만든다.
/// 둘 다 아니면 `None`이다.
fn yarn_lock(content: &str) -> Option<HashMap<String, String>> {
    yarn_v1(content).or_else(|| yarn_berry(content))
}

/// Yarn Berry lockfile. 최상위 `__metadata:` 블록이 있어야 한다. 항목은 큰따옴표로 감싼 서술자
/// (`name@npm:range`)를 `, `로 묶은 키 줄 아래 두 칸 들여쓴 `version: x` 줄이다. 서술자는 그대로
/// 넣고, `npm:` 서술자는 `name@range`로도 넣어 `package.json`의 선언과 바로 맞춘다.
/// workspace·patch 항목도 들어가지만 레지스트리 선언과 키가 달라 맞춰지지 않는다.
fn yarn_berry(content: &str) -> Option<HashMap<String, String>> {
    if !content.lines().any(|l| l.trim_end() == "__metadata:") {
        return None;
    }
    let mut versions = HashMap::new();
    let mut keys: Vec<String> = Vec::new();
    for line in content.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            keys = line
                .trim_end()
                .strip_suffix(':')
                .filter(|k| *k != "__metadata")
                .map(|k| k.trim_matches('"').split(", ").map(str::to_owned).collect())
                .unwrap_or_default();
        } else if let Some(v) = line.strip_prefix("  version: ") {
            let version = v.trim().trim_matches('"');
            for k in &keys {
                versions.insert(k.clone(), version.to_owned());
                if let Some((name, range)) = split_descriptor(k)
                    && let Some(range) = range.strip_prefix("npm:")
                {
                    versions.insert(format!("{name}@{range}"), version.to_owned());
                }
            }
        }
    }
    Some(versions)
}

/// `@scope/pkg@npm:^1` → (`@scope/pkg`, `npm:^1`). 스코프의 첫 `@`는 구분자가 아니다.
fn split_descriptor(d: &str) -> Option<(&str, &str)> {
    let at = d.get(1..)?.find('@')? + 1;
    Some((&d[..at], &d[at + 1..]))
}

/// Yarn 1 lockfile에서 `name@range` → version 표를 만든다. 헤더 `# yarn lockfile v1`이 없으면
/// (Berry 등) `None`이다. 항목은 따옴표 없는 키 줄(`pkg@^1.0.0, pkg@^1.2.0:`) 아래 두 칸
/// 들여쓴 `version "x"` 줄이다. 키의 큰따옴표는 벗기고(스코프 패키지, [추론]) 더 깊은
/// 들여쓰기 줄(`dependencies` 등)은 읽지 않는다.
fn yarn_v1(content: &str) -> Option<HashMap<String, String>> {
    let header = content
        .lines()
        .take_while(|l| l.starts_with('#') || l.trim().is_empty())
        .any(|l| l.trim() == "# yarn lockfile v1");
    if !header {
        return None;
    }
    let mut versions = HashMap::new();
    let mut keys: Vec<String> = Vec::new();
    for line in content.lines().filter(|l| !l.starts_with('#')) {
        if line.trim().is_empty() {
            keys.clear();
        } else if !line.starts_with(' ') {
            keys = line
                .trim_end()
                .strip_suffix(':')
                .map(|k| {
                    k.split(',')
                        .map(|s| s.trim().trim_matches('"').to_owned())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
        } else if let Some(v) = line.strip_prefix("  version ") {
            let version = v.trim().trim_matches('"');
            if !version.is_empty() && !v.starts_with(' ') {
                for k in &keys {
                    versions.insert(k.clone(), version.to_owned());
                }
            }
        }
    }
    Some(versions)
}

/// 이 디렉터리나 상위 디렉터리의 `pnpm-lock.yaml` 중 `importers`에 이 디렉터리의 상대 경로
/// (같은 디렉터리면 `.`)가 있는 가장 가까운 것: (위치, importer 키). pnpm workspace는
/// `pnpm-workspace.yaml`로 선언하므로 `package.json`의 `workspaces`를 보지 않는다.
fn find_pnpm_lock(st: &Npm, dir: &str) -> Option<(usize, String)> {
    let mut d = dir;
    loop {
        let want = join(d, "pnpm-lock.yaml");
        if let Some(i) = st.pnpm.iter().position(|(p, _)| *p == want) {
            let rel = if d.is_empty() {
                dir
            } else {
                dir.strip_prefix(d)?.trim_start_matches('/')
            };
            let importer = if rel.is_empty() { "." } else { rel };
            if st.pnpm[i].1.importers.contains(importer) {
                return Some((i, importer.to_owned()));
            }
        }
        if d.is_empty() {
            return None;
        }
        d = dir_of(d);
    }
}

const PNPM_SECTIONS: [&str; 3] = ["dependencies:", "devDependencies:", "optionalDependencies:"];

/// `pnpm-lock.yaml`(lockfileVersion 6·9)을 줄 단위로 읽는다. YAML 전체가 아니라 pnpm이 쓰는
/// 블록 형태만 본다: `importers:` 아래 두 칸 importer 키, 네 칸 의존성 섹션, 여섯 칸 이름,
/// 여덟 칸 `version:`. v6 단일 프로젝트의 최상위 의존성 섹션은 importer `.`로 본다 ([추론]).
/// `version`의 피어 접미사 `(…)`는 떼고 `link:`(워크스페이스)는 넣지 않는다.
/// 여러 YAML 문서(`---`)가 이어져 있어도 모두 읽는다. 다른 lockfileVersion이면 `None`이다.
fn pnpm_lock(content: &str) -> Option<PnpmLock> {
    let supported = content
        .lines()
        .filter_map(|l| l.strip_prefix("lockfileVersion:"))
        .any(|v| {
            let v = unquote(v);
            v.starts_with("6.") || v.starts_with("9.")
        });
    if !supported {
        return None;
    }
    let mut lock = PnpmLock::default();
    let mut in_importers = false;
    let mut importer: Option<String> = None;
    // 현재 의존성 섹션 줄의 들여쓰기. 이름은 +2, 필드는 +4다.
    let mut section: Option<usize> = None;
    let mut name: Option<String> = None;
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - trimmed.len();
        let key = trimmed.strip_suffix(':').map(unquote);
        if indent == 0 {
            in_importers = trimmed == "importers:";
            name = None;
            (importer, section) = if PNPM_SECTIONS.contains(&trimmed) {
                lock.importers.insert(".".to_owned());
                (Some(".".to_owned()), Some(0))
            } else {
                (None, None)
            };
            continue;
        }
        if in_importers && indent == 2 {
            // 의존성이 없는 importer는 `packages/ui: {}`처럼 한 줄로 쓴다.
            let k = key.or_else(|| trimmed.split_once(": ").map(|(k, _)| unquote(k)));
            if let Some(k) = &k {
                lock.importers.insert(k.clone());
            }
            (importer, section, name) = (k, None, None);
            continue;
        }
        if in_importers && indent == 4 {
            section = PNPM_SECTIONS.contains(&trimmed).then_some(4);
            name = None;
            continue;
        }
        let Some(base) = section else {
            continue;
        };
        if indent == base + 2 {
            name = key;
        } else if indent == base + 4
            && let (Some(imp), Some(n), Some(v)) =
                (&importer, &name, trimmed.strip_prefix("version:"))
        {
            let v = unquote(v);
            let v = v.split('(').next().unwrap_or_default();
            if !v.is_empty() && !v.starts_with("link:") {
                lock.versions.insert((imp.clone(), n.clone()), v.to_owned());
            }
        }
    }
    Some(lock)
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches(['\'', '"']).to_owned()
}

fn npm_locked(lock: &Value, member: &str, name: &str) -> Option<String> {
    let version = |v: Option<&Value>| v?.get("version")?.as_str().map(str::to_owned);
    if let Some(pkgs) = lock.get("packages").and_then(Value::as_object) {
        let nested = join(member, &format!("node_modules/{name}"));
        let hoisted = format!("node_modules/{name}");
        return version(pkgs.get(&nested)).or_else(|| version(pkgs.get(&hoisted)));
    }
    // lockfileVersion 1
    version(lock.get("dependencies")?.get(name))
}

// ---- Go ----

#[derive(Clone, Copy, PartialEq, Eq)]
enum GoBlock {
    None,
    Require,
    Replace,
    Other,
}

/// `require`만 의존성으로 낸다. `replace`는 적용하지 않고 `unsupported`로 남긴다.
/// `exclude`·`retract`는 의존성을 추가하지 않으므로 무시한다.
fn go(f: &SourceFile, out: &mut Extraction) {
    out.manifests.push(Manifest {
        path: f.path.to_owned(),
        ecosystem: Ecosystem::Go,
        lockfile: None,
    });
    let mut block = GoBlock::None;
    for raw in f.content.lines() {
        let line = raw.trim();
        let (kind, rest) = if block != GoBlock::None {
            if line == ")" {
                block = GoBlock::None;
                continue;
            }
            (block, line)
        } else {
            let mut toks = line.splitn(2, char::is_whitespace);
            let kind = match toks.next() {
                Some("require") => GoBlock::Require,
                Some("replace") => GoBlock::Replace,
                Some("exclude" | "retract") => GoBlock::Other,
                _ => continue,
            };
            let rest = toks.next().unwrap_or("").trim();
            if rest == "(" {
                block = kind;
                continue;
            }
            (kind, rest)
        };
        match kind {
            GoBlock::Require => go_require(f.path, rest, out),
            GoBlock::Replace if !rest.is_empty() && !rest.starts_with("//") => out.skip(
                f.path,
                UnsupportedReason::DirectiveNotApplied,
                Some(format!("replace {rest}")),
            ),
            _ => {}
        }
    }
}

fn go_require(path: &str, line: &str, out: &mut Extraction) {
    let (body, comment) = match line.split_once("//") {
        Some((b, c)) => (b.trim(), c.trim()),
        None => (line, ""),
    };
    if body.is_empty() {
        return;
    }
    let parts: Vec<&str> = body.split_whitespace().collect();
    let [name, version] = parts[..] else {
        out.skip(
            path,
            UnsupportedReason::UnrecognizedEntry,
            Some(line.to_owned()),
        );
        return;
    };
    let indirect = comment == "indirect" || comment.starts_with("indirect;");
    out.dependencies.push(Dependency {
        ecosystem: Ecosystem::Go,
        manifest_path: path.to_owned(),
        name: name.trim_matches('"').to_owned(),
        declared: Some(version.to_owned()),
        // go.mod의 require 버전은 정확한 최소 버전이다.
        resolved: Some(version.to_owned()),
        scope: if indirect {
            Scope::Indirect
        } else {
            Scope::Runtime
        },
        source: DependencySource::Registry,
    });
}

// ---- Cargo ----

/// `Cargo.lock`에서 레지스트리 패키지의 이름 → 버전 목록을 만든다. path·git 패키지와
/// workspace 멤버(`source` 없음)는 넣지 않는다. 같은 이름이 여러 버전일 수 있다.
fn cargo_lock(content: &str) -> Option<CargoVersions> {
    let lock = content.parse::<toml::Table>().ok()?;
    let mut versions = CargoVersions::new();
    let Some(packages) = lock.get("package") else {
        return Some(versions);
    };
    for p in packages.as_array()? {
        let field = |k: &str| p.get(k).and_then(toml::Value::as_str);
        let registry =
            field("source").is_some_and(|s| s.starts_with("registry+") || s.starts_with("sparse+"));
        if let (true, Some(name), Some(version)) = (registry, field("name"), field("version")) {
            versions
                .entry(name.to_owned())
                .or_default()
                .push(version.to_owned());
        }
    }
    Some(versions)
}

/// `Cargo.toml` 하나. `[workspace.dependencies]` 자체는 의존성으로 내지 않고 멤버의
/// `workspace = true` 상속에만 쓴다. `[patch]`·`[replace]`는 적용하지 않고 `directive_not_applied`로 남긴다.
/// 쓴 `Cargo.lock` 경로를 돌려준다.
fn cargo<'a>(f: &SourceFile<'a>, st: &Cargo<'a>, out: &mut Extraction) -> Option<&'a str> {
    let Some(doc) = cargo_manifest(st, f.path) else {
        out.skip(f.path, UnsupportedReason::ParseError, None);
        return None;
    };
    let dir = dir_of(f.path);
    let root = cargo_workspace_root(st, dir, doc);
    let lock_dir = root.as_ref().map_or(dir, |(d, _)| d.as_str());
    let lock_path = join(lock_dir, "Cargo.lock");
    let lock = st.locks.iter().find(|(p, _)| *p == lock_path);
    let used = lock.map(|(p, _)| *p);
    out.manifests.push(Manifest {
        path: f.path.to_owned(),
        ecosystem: Ecosystem::Cargo,
        lockfile: used.map(str::to_owned),
    });
    let versions = lock.and_then(|(_, v)| v.as_ref());
    let inherited = root
        .as_ref()
        .map(|(_, t)| *t)
        .and_then(|t| t.get("workspace")?.get("dependencies")?.as_table());

    let mut sections = Vec::new();
    cargo_sections("", doc, &mut sections);
    if let Some(targets) = doc.get("target").and_then(toml::Value::as_table) {
        for (cfg, t) in targets {
            if let Some(t) = t.as_table() {
                cargo_sections(&format!("target.{cfg}."), t, &mut sections);
            }
        }
    }
    for (section, deps, scope) in sections {
        let mut found = Vec::new();
        for (key, value) in deps {
            let entry = if value.get("workspace").and_then(toml::Value::as_bool) == Some(true) {
                inherited.and_then(|w| w.get(key))
            } else {
                Some(value)
            };
            let Some((name, declared, source)) = entry.and_then(|v| cargo_spec(key, v)) else {
                out.skip(
                    f.path,
                    UnsupportedReason::UnrecognizedEntry,
                    Some(format!("{section}.{key}")),
                );
                continue;
            };
            let resolved = match (source, &declared) {
                (DependencySource::Registry, d) => {
                    d.as_deref().and_then(cargo_exact).or_else(|| {
                        match versions?.get(&name)?.as_slice() {
                            [only] => Some(only.clone()),
                            _ => None,
                        }
                    })
                }
                _ => None,
            };
            found.push(Dependency {
                ecosystem: Ecosystem::Cargo,
                manifest_path: f.path.to_owned(),
                name,
                declared,
                resolved,
                scope,
                source,
            });
        }
        // 키가 아니라 `package`로 바꾼 실제 이름 순서로 낸다.
        found.sort_by(|a, b| a.name.cmp(&b.name));
        out.dependencies.extend(found);
    }
    if let Some(patch) = doc.get("patch").and_then(toml::Value::as_table) {
        for (registry, entries) in patch {
            for name in entries.as_table().into_iter().flat_map(|t| t.keys()) {
                out.skip(
                    f.path,
                    UnsupportedReason::DirectiveNotApplied,
                    Some(format!("patch.{registry}.{name}")),
                );
            }
        }
    }
    for spec in doc
        .get("replace")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(|t| t.keys())
    {
        out.skip(
            f.path,
            UnsupportedReason::DirectiveNotApplied,
            Some(format!("replace.{spec}")),
        );
    }
    used
}

fn cargo_sections<'t>(
    prefix: &str,
    t: &'t toml::Table,
    out: &mut Vec<(String, &'t toml::Table, Scope)>,
) {
    for (key, scope) in [
        ("dependencies", Scope::Runtime),
        ("dev-dependencies", Scope::Dev),
        // 빌드 스크립트 전용이라 배포 산출물에 들어가지 않는다 ([제안] dev로 분류).
        ("build-dependencies", Scope::Dev),
    ] {
        if let Some(deps) = t.get(key).and_then(toml::Value::as_table) {
            out.push((format!("{prefix}{key}"), deps, scope));
        }
    }
}

fn cargo_manifest<'s>(st: &'s Cargo, path: &str) -> Option<&'s toml::Table> {
    st.manifests
        .iter()
        .find(|(p, _)| *p == path)
        .and_then(|(_, t)| t.as_ref())
}

/// workspace 루트의 디렉터리와 manifest. 자신에 `[workspace]`가 있으면 자신이고,
/// `package.workspace`가 있으면 그 경로, 없으면 상위 디렉터리에서 `[workspace]`를 가진
/// 가장 가까운 `Cargo.toml`이다. 루트의 `members` 목록과 대조하지는 않는다 ([추론]).
fn cargo_workspace_root<'s>(
    st: &'s Cargo,
    dir: &str,
    doc: &'s toml::Table,
) -> Option<(String, &'s toml::Table)> {
    if doc.contains_key("workspace") {
        return Some((dir.to_owned(), doc));
    }
    let declared = doc
        .get("package")
        .and_then(|p| p.get("workspace"))
        .and_then(toml::Value::as_str);
    if let Some(rel) = declared {
        let root = normalize(dir, rel)?;
        let t = cargo_manifest(st, &join(&root, "Cargo.toml"))?;
        return t.contains_key("workspace").then_some((root, t));
    }
    let mut d = dir;
    while !d.is_empty() {
        d = dir_of(d);
        if let Some(t) = cargo_manifest(st, &join(d, "Cargo.toml"))
            && t.contains_key("workspace")
        {
            return Some((d.to_owned(), t));
        }
    }
    None
}

/// `dir` 기준 상대 경로를 저장소 상대 경로로 바꾼다. 저장소 밖이면 `None`.
fn normalize(dir: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}

/// 의존성 값 하나 → (패키지 이름, declared, source). `package`로 바꾼 이름은 실제 패키지
/// 이름을 낸다. `declared`는 `version` 요구사항이고, 없는 git 의존성은 `@tag|branch|rev`다.
fn cargo_spec(
    key: &str,
    value: &toml::Value,
) -> Option<(String, Option<String>, DependencySource)> {
    if let Some(version) = value.as_str() {
        return Some((
            key.to_owned(),
            Some(version.to_owned()),
            DependencySource::Registry,
        ));
    }
    let t = value.as_table()?;
    let field = |k: &str| t.get(k).and_then(toml::Value::as_str);
    let name = field("package").unwrap_or(key).to_owned();
    let (declared, source) = toml_source(t)?;
    Some((name, declared, source))
}

/// Cargo·Poetry 의존성 표의 (declared, source). `git`이 있으면 git(`declared`는 `version`,
/// 없으면 `@tag|branch|rev`), `path`가 있으면 path, `version`만 있으면 registry다.
fn toml_source(t: &toml::Table) -> Option<(Option<String>, DependencySource)> {
    let field = |k: &str| t.get(k).and_then(toml::Value::as_str);
    let version = field("version").map(str::to_owned);
    if t.contains_key("git") {
        let git_ref = ["tag", "branch", "rev"]
            .iter()
            .find_map(|k| field(k))
            .map(|r| format!("@{r}"));
        Some((version.or(git_ref), DependencySource::Git))
    } else if t.contains_key("path") {
        Some((version, DependencySource::Path))
    } else {
        version.map(|v| (Some(v), DependencySource::Registry))
    }
}

fn toml_table(v: Option<&toml::Value>) -> Option<&toml::Table> {
    v.and_then(toml::Value::as_table)
}

/// `=1.2.3`처럼 세 자리가 모두 있는 `=` 요구사항만 정확한 버전이다. `=1.2`는 범위다.
fn cargo_exact(declared: &str) -> Option<String> {
    let v = declared.trim().strip_prefix('=')?.trim();
    // 비교자 목록(`=1.2.3-beta.1, <2`)은 고정이 아니다.
    if v.contains([',', ' ', '\t', '*']) {
        return None;
    }
    let core = v.split(['-', '+']).next().unwrap_or(v);
    let parts: Vec<&str> = core.split('.').collect();
    (parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())))
    .then(|| v.to_owned())
}

// ---- Python requirements ----

/// `requirements*.txt`. `-r`·`-c` 참조는 따라가지 않고 `unsupported`로 남긴다.
fn python(f: &SourceFile, out: &mut Extraction) {
    out.manifests.push(Manifest {
        path: f.path.to_owned(),
        ecosystem: Ecosystem::Python,
        lockfile: None,
    });
    for logical in logical_lines(f.content) {
        let line = strip_comment(&logical).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('-') {
            // 짧은 옵션은 값이 붙어 올 수 있다 (`-rbase.txt`).
            let short = ["-r", "-c"].iter().any(|p| {
                line.strip_prefix(p)
                    .is_some_and(|r| !r.is_empty() && !r.starts_with('-'))
            });
            let long = ["--requirement", "--constraint"].iter().any(|p| {
                line.strip_prefix(p)
                    .is_some_and(|r| r.starts_with([' ', '\t', '=']))
            });
            let include = short || long;
            let reason = if include {
                UnsupportedReason::IncludeNotFollowed
            } else {
                UnsupportedReason::UnrecognizedEntry
            };
            out.skip(f.path, reason, Some(line.to_owned()));
            continue;
        }
        let (req, options) = split_options(line);
        // `--hash`는 무결성 정보라 의존성 해석에 영향이 없다. 나머지 옵션은 남긴다.
        let is_hash =
            |o: &str| o == "--hash" || o.starts_with("--hash=") || o.starts_with("--hash ");
        for opt in options.iter().filter(|o| !is_hash(o)) {
            out.skip(
                f.path,
                UnsupportedReason::UnrecognizedEntry,
                Some(opt.clone()),
            );
        }
        match python_requirement(req) {
            Some((name, declared, source)) => {
                let resolved = match (&declared, source) {
                    (Some(d), DependencySource::Registry) => pinned(d),
                    _ => None,
                };
                out.dependencies.push(Dependency {
                    ecosystem: Ecosystem::Python,
                    manifest_path: f.path.to_owned(),
                    name,
                    declared,
                    resolved,
                    scope: Scope::Runtime,
                    source,
                });
            }
            None => out.skip(
                f.path,
                UnsupportedReason::UnrecognizedEntry,
                Some(req.to_owned()),
            ),
        }
    }
}

/// 줄 끝 `\`로 이어진 줄을 하나로 합친다. 주석 줄은 다음 줄을 잇지 않는다.
fn logical_lines(content: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for raw in content.lines() {
        let continued = if raw.trim_start().starts_with('#') {
            None
        } else {
            raw.trim_end().strip_suffix('\\')
        };
        match continued {
            Some(part) => {
                cur.push_str(part);
                cur.push(' ');
            }
            None => {
                cur.push_str(raw);
                lines.push(std::mem::take(&mut cur));
            }
        }
    }
    if !cur.trim().is_empty() {
        lines.push(cur);
    }
    lines
}

/// `#`이 줄 처음이거나 공백 뒤에 올 때만 주석으로 본다 (URL의 `#egg=`는 유지).
fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'#' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            return &line[..i];
        }
    }
    line
}

/// 요구사항 뒤의 줄 단위 옵션(`--hash=...` 등)을 떼어 낸다.
fn split_options(line: &str) -> (&str, Vec<String>) {
    let bytes = line.as_bytes();
    let start = (1..bytes.len())
        .find(|&i| bytes[i - 1].is_ascii_whitespace() && line[i..].starts_with("--"));
    let Some(start) = start else {
        return (line, Vec::new());
    };
    let mut options: Vec<String> = Vec::new();
    for tok in line[start..].split_whitespace() {
        match options.last_mut() {
            Some(last) if !tok.starts_with("--") => {
                last.push(' ');
                last.push_str(tok);
            }
            _ => options.push(tok.to_owned()),
        }
    }
    (line[..start].trim_end(), options)
}

fn python_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn python_requirement(line: &str) -> Option<(String, Option<String>, DependencySource)> {
    let line = line.split(';').next().unwrap_or(line).trim();
    if line.starts_with("git+") {
        let (url, frag) = line.split_once('#').unwrap_or((line, ""));
        let name = frag.split('&').find_map(|kv| kv.strip_prefix("egg="))?;
        return Some((name.to_owned(), git_ref(url), DependencySource::Git));
    }
    // PEP 508 URL 요구사항: `name @ url`, 공백은 선택이다.
    if let Some((head, url)) = line.split_once('@') {
        let name = head.split('[').next().unwrap_or(head).trim();
        if python_name(name) {
            let url = url.trim();
            return if url.starts_with("git+") {
                Some((name.to_owned(), git_ref(url), DependencySource::Git))
            } else if url.starts_with("file:") {
                Some((name.to_owned(), None, DependencySource::Path))
            } else {
                None
            };
        }
    }
    let end = line
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
        .unwrap_or(line.len());
    let name = &line[..end];
    let mut rest = line[end..].trim_start();
    if rest.starts_with('[') {
        rest = rest.split_once(']')?.1.trim_start();
    }
    // PEP 508 괄호 형식: `requests (>=2.0)`.
    if let Some(inner) = rest.strip_prefix('(') {
        rest = inner.strip_suffix(')')?.trim();
    }
    if name.is_empty() || !(rest.is_empty() || rest.starts_with(['=', '<', '>', '!', '~'])) {
        return None;
    }
    let declared: String = rest.chars().filter(|c| !c.is_whitespace()).collect();
    let declared = (!declared.is_empty()).then_some(declared);
    Some((name.to_owned(), declared, DependencySource::Registry))
}

/// `git+https://host/x.git@v1` → `@v1`. 사용자 정보의 `@`는 ref로 보지 않는다.
fn git_ref(url: &str) -> Option<String> {
    let after_scheme = url.split_once("://").map_or(url, |(_, r)| r);
    let (repo, r) = after_scheme.rsplit_once('@')?;
    repo.contains('/').then(|| format!("@{r}"))
}

/// `==`·`===` 단일 고정 버전만 resolved로 본다 (와일드카드·복합 조건 제외).
fn pinned(declared: &str) -> Option<String> {
    let v = declared
        .strip_prefix("===")
        .or_else(|| declared.strip_prefix("=="))?;
    (!v.is_empty() && !v.contains([',', '*'])).then(|| v.to_owned())
}

// ---- Python pyproject ----

/// `pyproject.toml`. PEP 621 `[project]`, PEP 735 `[dependency-groups]`, Poetry `[tool.poetry]`를
/// 읽는다. 빌드 백엔드가 채우는 `dynamic` 의존성은 실행하지 않고 `directive_not_applied`로 남긴다.
fn pyproject(f: &SourceFile, out: &mut Extraction) {
    let Ok(doc) = f.content.parse::<toml::Table>() else {
        out.skip(f.path, UnsupportedReason::ParseError, None);
        return;
    };
    out.manifests.push(Manifest {
        path: f.path.to_owned(),
        ecosystem: Ecosystem::Python,
        lockfile: None,
    });
    if let Some(project) = toml_table(doc.get("project")) {
        if let Some(list) = project.get("dependencies") {
            pep508_list(f.path, "project.dependencies", list, Scope::Runtime, out);
        }
        for (extra, list) in toml_table(project.get("optional-dependencies"))
            .into_iter()
            .flatten()
        {
            let section = format!("project.optional-dependencies.{extra}");
            pep508_list(f.path, &section, list, Scope::Runtime, out);
        }
        let dynamic = project.get("dynamic").and_then(toml::Value::as_array);
        for key in dynamic
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
        {
            if key == "dependencies" || key == "optional-dependencies" {
                out.skip(
                    f.path,
                    UnsupportedReason::DirectiveNotApplied,
                    Some(format!("project.dynamic.{key}")),
                );
            }
        }
    }
    for (group, list) in toml_table(doc.get("dependency-groups"))
        .into_iter()
        .flatten()
    {
        let section = format!("dependency-groups.{group}");
        pep508_list(f.path, &section, list, Scope::Dev, out);
    }
    let Some(poetry) = toml_table(doc.get("tool")).and_then(|t| toml_table(t.get("poetry"))) else {
        return;
    };
    let mut sections: Vec<(String, &toml::Table, Scope)> = Vec::new();
    for (key, scope) in [
        ("dependencies", Scope::Runtime),
        ("dev-dependencies", Scope::Dev),
    ] {
        if let Some(deps) = toml_table(poetry.get(key)) {
            sections.push((format!("tool.poetry.{key}"), deps, scope));
        }
    }
    for (group, t) in toml_table(poetry.get("group")).into_iter().flatten() {
        if let Some(deps) = toml_table(t.get("dependencies")) {
            sections.push((
                format!("tool.poetry.group.{group}.dependencies"),
                deps,
                Scope::Dev,
            ));
        }
    }
    for (section, deps, scope) in sections {
        let mut found = Vec::new();
        for (key, value) in deps {
            // 주 의존성의 `python`은 패키지가 아니라 지원 Python 버전 제약이다 ([추론]).
            if section == "tool.poetry.dependencies" && key == "python" {
                continue;
            }
            let Some((declared, source)) = poetry_spec(value) else {
                out.skip(
                    f.path,
                    UnsupportedReason::UnrecognizedEntry,
                    Some(format!("{section}.{key}")),
                );
                continue;
            };
            let resolved = match (&declared, source) {
                (Some(d), DependencySource::Registry) => poetry_exact(d),
                _ => None,
            };
            found.push(Dependency {
                ecosystem: Ecosystem::Python,
                manifest_path: f.path.to_owned(),
                name: key.clone(),
                declared,
                resolved,
                scope,
                source,
            });
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        out.dependencies.extend(found);
    }
}

/// PEP 508 문자열 배열 하나. `{include-group = "x"}`는 그 그룹을 따로 읽으므로 건너뛴다.
fn pep508_list(path: &str, section: &str, list: &toml::Value, scope: Scope, out: &mut Extraction) {
    let Some(items) = list.as_array() else {
        out.skip(
            path,
            UnsupportedReason::UnrecognizedEntry,
            Some(section.to_owned()),
        );
        return;
    };
    let mut found = Vec::new();
    for item in items {
        let include = item.as_table().is_some_and(|t| {
            t.len() == 1 && t.get("include-group").is_some_and(toml::Value::is_str)
        });
        if include {
            continue;
        }
        let Some((name, declared, source)) = item.as_str().and_then(python_requirement) else {
            let detail = item
                .as_str()
                .map_or_else(|| section.to_owned(), |r| format!("{section}: {r}"));
            out.skip(path, UnsupportedReason::UnrecognizedEntry, Some(detail));
            continue;
        };
        let resolved = match (&declared, source) {
            (Some(d), DependencySource::Registry) => pinned(d),
            _ => None,
        };
        found.push(Dependency {
            ecosystem: Ecosystem::Python,
            manifest_path: path.to_owned(),
            name,
            declared,
            resolved,
            scope,
            source,
        });
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    out.dependencies.extend(found);
}

/// Poetry 의존성 값 → (declared, source). 여러 제약 배열과 `url` 의존성은 해석하지 않는다.
fn poetry_spec(value: &toml::Value) -> Option<(Option<String>, DependencySource)> {
    if let Some(version) = value.as_str() {
        return Some((Some(version.to_owned()), DependencySource::Registry));
    }
    let t = value.as_table()?;
    if t.contains_key("url") {
        return None;
    }
    toml_source(t)
}

/// Poetry는 연산자 없는 버전(`1.2.3`)과 `==1.2.3`을 정확한 버전으로 본다.
fn poetry_exact(declared: &str) -> Option<String> {
    let v = declared.trim();
    let v = v.strip_prefix("==").unwrap_or(v).trim();
    let version_chars = v
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'));
    (v.starts_with(|c: char| c.is_ascii_digit()) && version_chars).then(|| v.to_owned())
}

// ---- Python Pipfile ----

/// `Pipfile`. `[packages]`는 `runtime`, `[dev-packages]`와 사용자 정의 분류(`[docs]` 등)는 `dev`다.
/// 같은 디렉터리의 `Pipfile.lock`에서 같은 분류(`default`·`develop`·분류 이름)의 버전을 쓴다.
/// 쓴 `Pipfile.lock` 경로를 돌려준다.
fn pipfile<'a>(
    f: &SourceFile<'a>,
    locks: &[(&'a str, Option<Value>)],
    out: &mut Extraction,
) -> Option<&'a str> {
    let Ok(doc) = f.content.parse::<toml::Table>() else {
        out.skip(f.path, UnsupportedReason::ParseError, None);
        return None;
    };
    let lock_path = join(dir_of(f.path), "Pipfile.lock");
    let lock = locks.iter().find(|(p, _)| *p == lock_path);
    let used = lock.map(|(p, _)| *p);
    out.manifests.push(Manifest {
        path: f.path.to_owned(),
        ecosystem: Ecosystem::Python,
        lockfile: used.map(str::to_owned),
    });
    let lock_json = lock.and_then(|(_, v)| v.as_ref());
    let mut categories: Vec<&String> = doc
        .keys()
        .filter(|k| !matches!(k.as_str(), "source" | "requires" | "scripts" | "pipenv"))
        .collect();
    // packages, dev-packages, 나머지(이름순) 순서. sort_by_key는 안정 정렬이다.
    categories.sort_by_key(|k| match k.as_str() {
        "packages" => 0,
        "dev-packages" => 1,
        _ => 2,
    });
    for category in categories {
        let (scope, lock_key) = match category.as_str() {
            "packages" => (Scope::Runtime, "default"),
            "dev-packages" => (Scope::Dev, "develop"),
            other => (Scope::Dev, other),
        };
        let Some(deps) = toml_table(doc.get(category.as_str())) else {
            out.skip(
                f.path,
                UnsupportedReason::UnrecognizedEntry,
                Some(category.clone()),
            );
            continue;
        };
        let locked = lock_json
            .and_then(|l| l.get(lock_key))
            .and_then(Value::as_object);
        let mut found = Vec::new();
        for (name, spec) in deps {
            let Some((declared, source)) = pipfile_spec(spec) else {
                out.skip(
                    f.path,
                    UnsupportedReason::UnrecognizedEntry,
                    Some(format!("{category}.{name}")),
                );
                continue;
            };
            let resolved = match source {
                DependencySource::Registry => {
                    pipfile_locked(locked, name).or_else(|| declared.as_deref().and_then(pinned))
                }
                _ => None,
            };
            found.push(Dependency {
                ecosystem: Ecosystem::Python,
                manifest_path: f.path.to_owned(),
                name: name.clone(),
                declared,
                resolved,
                scope,
                source,
            });
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        out.dependencies.extend(found);
    }
    used
}

/// Pipfile 의존성 값 → (declared, source). git ref 키는 `ref`다. `file` URL 의존성은 해석하지 않는다.
fn pipfile_spec(value: &toml::Value) -> Option<(Option<String>, DependencySource)> {
    if let Some(version) = value.as_str() {
        return Some((Some(version.to_owned()), DependencySource::Registry));
    }
    let t = value.as_table()?;
    let field = |k: &str| t.get(k).and_then(toml::Value::as_str);
    let version = field("version").map(str::to_owned);
    if t.contains_key("git") {
        let git_ref = field("ref").map(|r| format!("@{r}"));
        Some((version.or(git_ref), DependencySource::Git))
    } else if t.contains_key("path") {
        Some((version, DependencySource::Path))
    } else if t.contains_key("file") {
        None
    } else {
        version.map(|v| (Some(v), DependencySource::Registry))
    }
}

/// lock 분류에서 이름을 PEP 503 정규화로 비교해 `==x`의 `x`를 돌려준다. lock 키의 대소문자는
/// pipenv 설정(`package_name_case`)에 따라 달라질 수 있다.
fn pipfile_locked(locked: Option<&serde_json::Map<String, Value>>, name: &str) -> Option<String> {
    let want = pep503(name);
    let (_, entry) = locked?.iter().find(|(k, _)| pep503(k) == want)?;
    let version = entry.get("version")?.as_str()?;
    version.strip_prefix("==").map(str::to_owned)
}

/// PEP 503 이름 정규화: 소문자, `-`·`_`·`.` 연속은 `-` 하나.
fn pep503(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut sep = false;
    for c in name.chars() {
        if matches!(c, '-' | '_' | '.') {
            sep = true;
        } else {
            if sep && !out.is_empty() {
                out.push('-');
            }
            sep = false;
            out.push(c.to_ascii_lowercase());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! fx {
        ($case:literal, $file:literal) => {
            SourceFile {
                path: $file,
                content: include_str!(concat!(
                    "../../../../../tests/fixtures/analysis/manifest/cases/",
                    $case,
                    "/",
                    $file
                )),
            }
        };
    }

    macro_rules! expected {
        ($case:literal) => {
            include_str!(concat!(
                "../../../../../tests/fixtures/analysis/manifest/cases/",
                $case,
                "/expected.json"
            ))
        };
    }

    fn check(case: &str, files: &[SourceFile], expected: &str) {
        let mut want: Value = serde_json::from_str(expected).expect("expected.json");
        let obj = want.as_object_mut().expect("object");
        assert_eq!(
            obj.remove("case").as_ref().and_then(Value::as_str),
            Some(case)
        );
        assert_eq!(
            obj.remove("contract_version")
                .as_ref()
                .and_then(Value::as_str),
            Some(CONTRACT_VERSION)
        );
        let got = serde_json::to_value(extract(files)).expect("serialize");
        assert_eq!(got, want, "case {case}");
    }

    #[test]
    fn fixture_cases_match_expected() {
        check(
            "npm-lock-v3",
            &[
                fx!("npm-lock-v3", "package.json"),
                fx!("npm-lock-v3", "package-lock.json"),
            ],
            expected!("npm-lock-v3"),
        );
        check(
            "npm-workspace",
            &[
                fx!("npm-workspace", "package.json"),
                fx!("npm-workspace", "packages/web/package.json"),
                fx!("npm-workspace", "packages/ui/package.json"),
            ],
            expected!("npm-workspace"),
        );
        check(
            "pnpm-workspace",
            &[
                fx!("pnpm-workspace", "package.json"),
                fx!("pnpm-workspace", "apps/web/package.json"),
                fx!("pnpm-workspace", "packages/ui/package.json"),
                fx!("pnpm-workspace", "pnpm-lock.yaml"),
            ],
            expected!("pnpm-workspace"),
        );
        check(
            "yarn-berry",
            &[
                fx!("yarn-berry", "package.json"),
                fx!("yarn-berry", "packages/app/package.json"),
                fx!("yarn-berry", "packages/lib/package.json"),
                fx!("yarn-berry", "yarn.lock"),
            ],
            expected!("yarn-berry"),
        );
        check(
            "yarn-lock-v1",
            &[
                fx!("yarn-lock-v1", "package.json"),
                fx!("yarn-lock-v1", "yarn.lock"),
            ],
            expected!("yarn-lock-v1"),
        );
        check(
            "go-module",
            &[fx!("go-module", "go.mod")],
            expected!("go-module"),
        );
        check(
            "python-requirements",
            &[fx!("python-requirements", "requirements.txt")],
            expected!("python-requirements"),
        );
        check(
            "python-pyproject",
            &[fx!("python-pyproject", "pyproject.toml")],
            expected!("python-pyproject"),
        );
        check(
            "python-pipfile",
            &[
                fx!("python-pipfile", "Pipfile"),
                fx!("python-pipfile", "Pipfile.lock"),
            ],
            expected!("python-pipfile"),
        );
        check(
            "cargo-workspace",
            &[
                fx!("cargo-workspace", "Cargo.toml"),
                fx!("cargo-workspace", "Cargo.lock"),
            ],
            expected!("cargo-workspace"),
        );
    }

    fn file<'a>(path: &'a str, content: &'a str) -> SourceFile<'a> {
        SourceFile { path, content }
    }

    fn reasons(out: &Extraction) -> Vec<(&str, UnsupportedReason, Option<&str>)> {
        out.unsupported
            .iter()
            .map(|u| (u.path.as_str(), u.reason, u.detail.as_deref()))
            .collect()
    }

    #[test]
    fn unimplemented_ecosystems_are_reported_not_dropped() {
        let files = [
            file("web/pnpm-lock.yaml", "lockfileVersion: 5.4\n"),
            file("poetry.lock", "[[package]]\n"),
            file("uv.lock", "version = 1\n"),
        ];
        let out = extract(&files);
        assert!(out.manifests.is_empty() && out.dependencies.is_empty());
        assert_eq!(
            reasons(&out),
            [
                (
                    "web/pnpm-lock.yaml",
                    UnsupportedReason::LockfileNotSupported,
                    None
                ),
                ("poetry.lock", UnsupportedReason::LockfileNotSupported, None),
                ("uv.lock", UnsupportedReason::LockfileNotSupported, None),
            ]
        );
    }

    const PNPM_V6_SINGLE: &str = "lockfileVersion: '6.0'\n\ndependencies:\n  left-pad:\n    specifier: ^1.3.0\n    version: 1.3.0\n";
    const PNPM_V9_X2: &str = "lockfileVersion: '9.0'\n\nimporters:\n\n  .:\n    dependencies:\n      x:\n        specifier: ^1\n        version: 2.0.0\n";
    const PNPM_V9_OTHER: &str = "lockfileVersion: '9.0'\n\nimporters:\n\n  other: {}\n";

    #[test]
    fn pnpm_lock_is_used_after_package_lock_and_only_for_listed_importers() {
        let files = [
            file(
                "a/package.json",
                r#"{"dependencies":{"left-pad":"^1.3.0"}}"#,
            ),
            file("a/pnpm-lock.yaml", PNPM_V6_SINGLE),
            file("b/package.json", r#"{"dependencies":{"x":"^1"}}"#),
            file(
                "b/package-lock.json",
                r#"{"lockfileVersion":3,"packages":{"node_modules/x":{"version":"1.0.0"}}}"#,
            ),
            file("b/pnpm-lock.yaml", PNPM_V9_X2),
            file("c/pnpm-lock.yaml", PNPM_V9_X2),
            file("e/pkg/package.json", r#"{"dependencies":{"y":"^1"}}"#),
            file("e/pnpm-lock.yaml", PNPM_V9_OTHER),
        ];
        let out = extract(&files);
        let locks: Vec<_> = out
            .manifests
            .iter()
            .map(|m| (m.path.as_str(), m.lockfile.as_deref()))
            .collect();
        assert_eq!(
            locks,
            [
                ("a/package.json", Some("a/pnpm-lock.yaml")),
                ("b/package.json", Some("b/package-lock.json")),
                ("e/pkg/package.json", None),
            ]
        );
        assert_eq!(
            deps(&out),
            [
                (
                    "left-pad",
                    Some("^1.3.0"),
                    Some("1.3.0"),
                    DependencySource::Registry
                ),
                ("x", Some("^1"), Some("1.0.0"), DependencySource::Registry),
                ("y", Some("^1"), None, DependencySource::Registry),
            ]
        );
        // 가려진 b/pnpm-lock.yaml은 manifest가 있으므로 보고하지 않는다.
        assert_eq!(
            reasons(&out),
            [
                (
                    "c/pnpm-lock.yaml",
                    UnsupportedReason::UnrecognizedEntry,
                    Some("lockfile without manifest")
                ),
                (
                    "e/pnpm-lock.yaml",
                    UnsupportedReason::UnrecognizedEntry,
                    Some("lockfile without manifest")
                ),
            ]
        );
    }

    const YARN_V1: &str = "# yarn lockfile v1\n\n\nleft-pad@^1.3.0:\n  version \"1.3.0\"\n";

    #[test]
    fn yarn_v1_resolves_by_declared_range_and_only_when_the_key_matches() {
        let files = [
            file(
                "package.json",
                r#"{"dependencies":{"left-pad":"^1.3.0","other":"^2.0.0"}}"#,
            ),
            file("yarn.lock", YARN_V1),
        ];
        let out = extract(&files);
        assert_eq!(out.manifests[0].lockfile.as_deref(), Some("yarn.lock"));
        let resolved: Vec<_> = out
            .dependencies
            .iter()
            .map(|d| (d.name.as_str(), d.resolved.as_deref()))
            .collect();
        assert_eq!(resolved, [("left-pad", Some("1.3.0")), ("other", None)]);
        assert!(out.unsupported.is_empty());
    }

    #[test]
    fn a_workspace_member_uses_the_root_yarn_lock() {
        let files = [
            file("package.json", r#"{"workspaces":["web"]}"#),
            file(
                "web/package.json",
                r#"{"name":"web","dependencies":{"left-pad":"^1.3.0"}}"#,
            ),
            file("yarn.lock", YARN_V1),
        ];
        let out = extract(&files);
        assert_eq!(out.manifests[1].lockfile.as_deref(), Some("yarn.lock"));
        assert_eq!(out.dependencies[0].resolved.as_deref(), Some("1.3.0"));
        assert!(out.unsupported.is_empty());
    }

    #[test]
    fn package_lock_wins_over_yarn_lock() {
        let files = [
            file("package.json", r#"{"dependencies":{"left-pad":"^1.3.0"}}"#),
            file(
                "package-lock.json",
                r#"{"lockfileVersion":3,"packages":{"node_modules/left-pad":{"version":"1.9.9"}}}"#,
            ),
            file("yarn.lock", YARN_V1),
        ];
        let out = extract(&files);
        assert_eq!(
            out.manifests[0].lockfile.as_deref(),
            Some("package-lock.json")
        );
        assert_eq!(out.dependencies[0].resolved.as_deref(), Some("1.9.9"));
        // The shadowed yarn.lock belongs to a manifest, so it is not "without manifest".
        assert!(out.unsupported.is_empty());
    }

    #[test]
    fn a_yarn_lock_that_is_neither_v1_nor_berry_stays_unsupported() {
        let files = [
            file("package.json", r#"{"dependencies":{"left-pad":"^1.3.0"}}"#),
            file("yarn.lock", "\"left-pad@npm:^1.3.0\":\n  version: 1.3.0\n"),
        ];
        let out = extract(&files);
        assert_eq!(out.manifests[0].lockfile, None);
        assert_eq!(out.dependencies[0].resolved, None);
        assert_eq!(
            reasons(&out),
            [("yarn.lock", UnsupportedReason::LockfileNotSupported, None)]
        );
    }

    #[test]
    fn yarn_berry_matches_npm_descriptors_and_raw_protocol_specs() {
        let berry = "__metadata:\n  version: 10\n  cacheKey: 10\n\n\
            \"left-pad@npm:^1.3.0, left-pad@npm:^1.3.1\":\n  version: 1.3.1\n  resolution: \"left-pad@npm:1.3.1\"\n\n\
            \"alias@npm:other@^2\":\n  version: 2.0.0\n";
        let files = [
            file(
                "package.json",
                r#"{"dependencies":{"left-pad":"^1.3.0","alias":"npm:other@^2","nope":"^9"}}"#,
            ),
            file("yarn.lock", berry),
        ];
        let out = extract(&files);
        assert_eq!(out.manifests[0].lockfile.as_deref(), Some("yarn.lock"));
        let resolved: Vec<_> = out
            .dependencies
            .iter()
            .map(|d| (d.name.as_str(), d.resolved.as_deref()))
            .collect();
        assert_eq!(
            resolved,
            [
                ("alias", Some("2.0.0")),
                ("left-pad", Some("1.3.1")),
                ("nope", None)
            ]
        );
        assert!(out.unsupported.is_empty());
    }

    #[test]
    fn split_descriptor_keeps_the_scope_at() {
        assert_eq!(
            split_descriptor("@scope/pkg@npm:^2.0.0"),
            Some(("@scope/pkg", "npm:^2.0.0"))
        );
        assert_eq!(
            split_descriptor("pkg@npm:1.0.0"),
            Some(("pkg", "npm:1.0.0"))
        );
        assert_eq!(split_descriptor("pkg"), None);
    }

    #[test]
    fn a_yarn_v1_lock_without_a_manifest_is_reported() {
        let out = extract(&[file("yarn.lock", YARN_V1)]);
        assert_eq!(
            reasons(&out),
            [(
                "yarn.lock",
                UnsupportedReason::UnrecognizedEntry,
                Some("lockfile without manifest")
            )]
        );
    }

    #[test]
    fn invalid_package_json_is_a_parse_error() {
        let files = [file("package.json", "{ not json")];
        let out = extract(&files);
        assert_eq!(out.unsupported[0].reason, UnsupportedReason::ParseError);
        assert!(out.manifests.is_empty());
    }

    #[test]
    fn shared_invalid_lock_reported_once() {
        let files = [
            file("package.json", r#"{"workspaces":["a","b"]}"#),
            file("a/package.json", r#"{"name":"a"}"#),
            file("b/package.json", r#"{"name":"b"}"#),
            file("package-lock.json", "{ broken"),
        ];
        let out = extract(&files);
        assert_eq!(
            reasons(&out),
            [("package-lock.json", UnsupportedReason::ParseError, None)]
        );
        assert!(
            out.manifests
                .iter()
                .all(|m| m.lockfile.as_deref() == Some("package-lock.json"))
        );
    }

    #[test]
    fn orphan_lock_is_reported() {
        let files = [file(
            "tools/package-lock.json",
            r#"{"lockfileVersion":3,"packages":{}}"#,
        )];
        let out = extract(&files);
        assert_eq!(
            reasons(&out),
            [(
                "tools/package-lock.json",
                UnsupportedReason::UnrecognizedEntry,
                Some("lockfile without manifest")
            )]
        );
    }

    #[test]
    fn ancestor_lock_only_for_declared_workspaces() {
        let files = [
            file("package.json", r#"{"name":"root"}"#),
            file(
                "package-lock.json",
                r#"{"lockfileVersion":3,"packages":{"node_modules/x":{"version":"9.9.9"}}}"#,
            ),
            file(
                "tools/cli/package.json",
                r#"{"name":"cli","dependencies":{"x":"^1"}}"#,
            ),
        ];
        let out = extract(&files);
        assert_eq!(out.manifests[1].lockfile, None);
        assert_eq!(out.dependencies[0].resolved, None);
    }

    #[test]
    fn npm_lock_v1_and_spec_sources() {
        let files = [
            file(
                "apps/a/package.json",
                r#"{"name":"a","dependencies":{"x":"^1","y":"file:../y","z":"github:o/z","s":"o/s#v1","t":"https://example.com/t.tgz","n":"npm:other@1"}}"#,
            ),
            file("package.json", r#"{"workspaces":["apps/*"]}"#),
            file(
                "package-lock.json",
                r#"{"lockfileVersion":1,"dependencies":{"x":{"version":"1.2.0"},"n":{"version":"1.0.0"}}}"#,
            ),
        ];
        let out = extract(&files);
        assert_eq!(
            out.manifests[0].lockfile.as_deref(),
            Some("package-lock.json")
        );
        let got: Vec<_> = out
            .dependencies
            .iter()
            .map(|d| (d.name.as_str(), d.resolved.as_deref(), d.source))
            .collect();
        assert_eq!(
            got,
            [
                ("n", Some("1.0.0"), DependencySource::Registry),
                ("s", None, DependencySource::Git),
                ("x", Some("1.2.0"), DependencySource::Registry),
                ("y", None, DependencySource::Path),
                ("z", None, DependencySource::Git),
            ]
        );
        assert_eq!(
            reasons(&out),
            [(
                "apps/a/package.json",
                UnsupportedReason::UnrecognizedEntry,
                Some("dependencies.t")
            )]
        );
    }

    #[test]
    fn npm_lock_v3_prefers_nested_member_entry() {
        let files = [
            file(
                "packages/a/package.json",
                r#"{"name":"a","dependencies":{"x":"^1"}}"#,
            ),
            file("package.json", r#"{"workspaces":["packages/*"]}"#),
            file(
                "package-lock.json",
                r#"{"lockfileVersion":3,"packages":{"node_modules/x":{"version":"1.0.0"},"packages/a/node_modules/x":{"version":"1.5.0"}}}"#,
            ),
        ];
        let out = extract(&files);
        assert_eq!(out.dependencies[0].resolved.as_deref(), Some("1.5.0"));
    }

    #[test]
    fn go_single_line_require_replace_and_comments() {
        let files = [file(
            "svc/go.mod",
            "module m\nrequire github.com/a/b v1.0.0 // indirect; test\n// require x y\nreplace github.com/a/b => ../b\nexclude (\n\tgithub.com/c/d v0.1.0\n)\n",
        )];
        let out = extract(&files);
        assert_eq!(out.dependencies.len(), 1);
        assert_eq!(out.dependencies[0].scope, Scope::Indirect);
        assert_eq!(out.dependencies[0].manifest_path, "svc/go.mod");
        assert_eq!(
            reasons(&out),
            [(
                "svc/go.mod",
                UnsupportedReason::DirectiveNotApplied,
                Some("replace github.com/a/b => ../b")
            )]
        );
    }

    fn deps(out: &Extraction) -> Vec<(&str, Option<&str>, Option<&str>, DependencySource)> {
        out.dependencies
            .iter()
            .map(|d| {
                (
                    d.name.as_str(),
                    d.declared.as_deref(),
                    d.resolved.as_deref(),
                    d.source,
                )
            })
            .collect()
    }

    #[test]
    fn python_line_forms() {
        let files = [file(
            "requirements-dev.txt",
            "# comment\nrequests[socks]>=2.31, <3 ; python_version >= '3.9'\nblack===24.1.0  # pinned\nlib @ git+https://github.com/o/lib.git@abc\ntight@git+https://github.com/o/tight.git@v2\nlocal@ file:///src/local\n--index-url https://example.com\n./local-pkg\n-c constraints.txt\n",
        )];
        let out = extract(&files);
        assert_eq!(
            deps(&out),
            [
                (
                    "requests",
                    Some(">=2.31,<3"),
                    None,
                    DependencySource::Registry
                ),
                (
                    "black",
                    Some("===24.1.0"),
                    Some("24.1.0"),
                    DependencySource::Registry
                ),
                ("lib", Some("@abc"), None, DependencySource::Git),
                ("tight", Some("@v2"), None, DependencySource::Git),
                ("local", None, None, DependencySource::Path),
            ]
        );
        let p = "requirements-dev.txt";
        assert_eq!(
            reasons(&out),
            [
                (
                    p,
                    UnsupportedReason::UnrecognizedEntry,
                    Some("--index-url https://example.com")
                ),
                (p, UnsupportedReason::UnrecognizedEntry, Some("./local-pkg")),
                (
                    p,
                    UnsupportedReason::IncludeNotFollowed,
                    Some("-c constraints.txt")
                ),
            ]
        );
    }

    #[test]
    fn python_continuation_lines_and_hash_options() {
        let files = [file(
            "requirements.txt",
            "django==4.2.1 \\\n    --hash=sha256:aaa \\\n    --hash=sha256:bbb\n# note \\\nnumpy==2.0 --config-settings=x=1\nparen (>=2.0)\n-rbase.txt\n-e git+https://example.com/e.git#egg=e\n",
        )];
        let out = extract(&files);
        assert_eq!(
            deps(&out),
            [
                (
                    "django",
                    Some("==4.2.1"),
                    Some("4.2.1"),
                    DependencySource::Registry
                ),
                (
                    "numpy",
                    Some("==2.0"),
                    Some("2.0"),
                    DependencySource::Registry
                ),
                ("paren", Some(">=2.0"), None, DependencySource::Registry),
            ]
        );
        let p = "requirements.txt";
        assert_eq!(
            reasons(&out),
            [
                (
                    p,
                    UnsupportedReason::UnrecognizedEntry,
                    Some("--config-settings=x=1")
                ),
                (p, UnsupportedReason::IncludeNotFollowed, Some("-rbase.txt")),
                (
                    p,
                    UnsupportedReason::UnrecognizedEntry,
                    Some("-e git+https://example.com/e.git#egg=e")
                ),
            ]
        );
    }

    const CARGO_ROOT: &str = r#"
[workspace]
members = ["crates/app"]

[workspace.dependencies]
serde = "1.0"

[patch.crates-io]
serde = { path = "vendor/serde" }
"#;

    const CARGO_APP: &str = r#"
[package]
name = "app"
version = "0.1.0"

[dependencies]
serde = { workspace = true, features = ["derive"] }
missing = { workspace = true }
rx = { package = "regex", version = "1.10" }
tool = { git = "https://example.com/tool.git", tag = "v2" }

[target.'cfg(windows)'.build-dependencies]
cc = "=1.2.3"
"#;

    const CARGO_LOCK: &str = r#"
version = 4

[[package]]
name = "app"
version = "0.1.0"

[[package]]
name = "serde"
version = "1.0.229"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "regex"
version = "1.10.6"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "regex"
version = "1.11.1"
source = "sparse+https://index.crates.io/"

[[package]]
name = "tool"
version = "2.0.0"
source = "git+https://example.com/tool.git?tag=v2#abc123"
"#;

    #[test]
    fn a_cargo_workspace_member_inherits_and_uses_the_root_lock() {
        let files = [
            file("Cargo.toml", CARGO_ROOT),
            file("crates/app/Cargo.toml", CARGO_APP),
            file("Cargo.lock", CARGO_LOCK),
        ];
        let out = extract(&files);
        let locks: Vec<_> = out
            .manifests
            .iter()
            .map(|m| (m.path.as_str(), m.lockfile.as_deref()))
            .collect();
        assert_eq!(
            locks,
            [
                ("Cargo.toml", Some("Cargo.lock")),
                ("crates/app/Cargo.toml", Some("Cargo.lock")),
            ]
        );
        assert_eq!(
            deps(&out),
            [
                // 이름은 `package`의 실제 이름, 잠긴 버전이 둘이면 고르지 않는다.
                ("regex", Some("1.10"), None, DependencySource::Registry),
                (
                    "serde",
                    Some("1.0"),
                    Some("1.0.229"),
                    DependencySource::Registry
                ),
                ("tool", Some("@v2"), None, DependencySource::Git),
                (
                    "cc",
                    Some("=1.2.3"),
                    Some("1.2.3"),
                    DependencySource::Registry
                ),
            ]
        );
        assert!(
            out.dependencies
                .iter()
                .all(|d| d.ecosystem == Ecosystem::Cargo)
        );
        assert_eq!(out.dependencies[3].scope, Scope::Dev);
        assert_eq!(
            reasons(&out),
            [
                (
                    "Cargo.toml",
                    UnsupportedReason::DirectiveNotApplied,
                    Some("patch.crates-io.serde")
                ),
                (
                    "crates/app/Cargo.toml",
                    UnsupportedReason::UnrecognizedEntry,
                    Some("dependencies.missing")
                ),
            ]
        );
    }

    #[test]
    fn cargo_lock_without_manifest_and_parse_errors_are_reported() {
        let files = [
            file("a/Cargo.toml", "[dependencies]\nx = \"=1.2\"\n"),
            file("b/Cargo.lock", "version = 4\n"),
            file("c/Cargo.toml", "[dependencies\n"),
            file("d/Cargo.lock", "not toml ["),
        ];
        let out = extract(&files);
        assert_eq!(out.manifests.len(), 1);
        assert_eq!(out.manifests[0].lockfile, None);
        // `=1.2`는 범위라 lockfile 없이는 resolved가 없다.
        assert_eq!(
            deps(&out),
            [("x", Some("=1.2"), None, DependencySource::Registry)]
        );
        assert_eq!(
            reasons(&out),
            [
                ("d/Cargo.lock", UnsupportedReason::ParseError, None),
                ("c/Cargo.toml", UnsupportedReason::ParseError, None),
                (
                    "b/Cargo.lock",
                    UnsupportedReason::UnrecognizedEntry,
                    Some("lockfile without manifest")
                ),
            ]
        );
    }

    #[test]
    fn cargo_dependencies_are_ordered_by_the_real_package_name() {
        let files = [file(
            "Cargo.toml",
            "[dependencies]\na = { package = \"zeta\", version = \"1\" }\nb = { package = \"alpha\", version = \"1\" }\n",
        )];
        let names: Vec<_> = extract(&files)
            .dependencies
            .into_iter()
            .map(|d| d.name)
            .collect();
        assert_eq!(names, ["alpha", "zeta"]);
    }

    const POETRY: &str = r#"
[project]
name = "app"
dynamic = ["dependencies"]

[tool.poetry.dependencies]
python = "^3.11"
django = "4.2.7"
httpx = "^0.27"
utils = { path = "../utils", develop = true }
lib = { git = "https://example.com/lib.git", branch = "main" }
tarball = { url = "https://example.com/t.tar.gz" }
multi = [{ version = "<2", python = "<3.10" }, { version = "^2", python = ">=3.10" }]

[tool.poetry.group.dev.dependencies]
pytest = { version = "==8.3.3", extras = ["x"] }
"#;

    #[test]
    fn poetry_dependencies_skip_python_and_report_what_is_not_parsed() {
        let out = extract(&[file("pyproject.toml", POETRY)]);
        assert_eq!(
            deps(&out),
            [
                // Poetry는 연산자 없는 버전을 정확한 버전으로 본다.
                (
                    "django",
                    Some("4.2.7"),
                    Some("4.2.7"),
                    DependencySource::Registry
                ),
                ("httpx", Some("^0.27"), None, DependencySource::Registry),
                ("lib", Some("@main"), None, DependencySource::Git),
                ("utils", None, None, DependencySource::Path),
                (
                    "pytest",
                    Some("==8.3.3"),
                    Some("8.3.3"),
                    DependencySource::Registry
                ),
            ]
        );
        assert_eq!(out.dependencies[4].scope, Scope::Dev);
        assert_eq!(
            reasons(&out),
            [
                (
                    "pyproject.toml",
                    UnsupportedReason::DirectiveNotApplied,
                    Some("project.dynamic.dependencies")
                ),
                (
                    "pyproject.toml",
                    UnsupportedReason::UnrecognizedEntry,
                    Some("tool.poetry.dependencies.multi")
                ),
                (
                    "pyproject.toml",
                    UnsupportedReason::UnrecognizedEntry,
                    Some("tool.poetry.dependencies.tarball")
                ),
            ]
        );
    }

    #[test]
    fn pyproject_reports_bad_entries_and_parse_errors() {
        let files = [
            file(
                "a/pyproject.toml",
                "[project]\ndependencies = [\"ok>=1\", \"bad @ https://x/y.whl\", 3]\n",
            ),
            file("b/pyproject.toml", "[project\n"),
        ];
        let out = extract(&files);
        assert_eq!(out.manifests.len(), 1);
        assert_eq!(
            deps(&out),
            [("ok", Some(">=1"), None, DependencySource::Registry)]
        );
        assert_eq!(
            reasons(&out),
            [
                (
                    "a/pyproject.toml",
                    UnsupportedReason::UnrecognizedEntry,
                    Some("project.dependencies: bad @ https://x/y.whl")
                ),
                (
                    "a/pyproject.toml",
                    UnsupportedReason::UnrecognizedEntry,
                    Some("project.dependencies")
                ),
                ("b/pyproject.toml", UnsupportedReason::ParseError, None),
            ]
        );
    }

    #[test]
    fn pipfile_without_lock_uses_pins_and_reports_what_is_not_parsed() {
        let files = [
            file(
                "app/Pipfile",
                "[packages]\nflask = \"==3.0.3\"\nwheel = {file = \"https://x/w.whl\"}\nbare = {extras = [\"a\"]}\n\n[scripts]\nstart = \"python app.py\"\n",
            ),
            file("Pipfile.lock", "{\"default\": {}}"),
            file("bad/Pipfile", "[packages\n"),
            file("bad/Pipfile.lock", "{"),
        ];
        let out = extract(&files);
        assert_eq!(out.manifests.len(), 1);
        assert_eq!(out.manifests[0].lockfile, None);
        assert_eq!(
            deps(&out),
            [(
                "flask",
                Some("==3.0.3"),
                Some("3.0.3"),
                DependencySource::Registry
            )]
        );
        assert_eq!(
            reasons(&out),
            [
                ("bad/Pipfile.lock", UnsupportedReason::ParseError, None),
                (
                    "app/Pipfile",
                    UnsupportedReason::UnrecognizedEntry,
                    Some("packages.bare")
                ),
                (
                    "app/Pipfile",
                    UnsupportedReason::UnrecognizedEntry,
                    Some("packages.wheel")
                ),
                ("bad/Pipfile", UnsupportedReason::ParseError, None),
                (
                    "Pipfile.lock",
                    UnsupportedReason::UnrecognizedEntry,
                    Some("lockfile without manifest")
                ),
            ]
        );
    }

    #[test]
    fn pep503_normalizes_case_and_separator_runs() {
        assert_eq!(pep503("Flask_Login"), "flask-login");
        assert_eq!(pep503("zope..interface"), "zope-interface");
        assert_eq!(pep503("a-_.b"), "a-b");
    }

    #[test]
    fn poetry_exact_accepts_bare_and_double_equals_versions_only() {
        assert_eq!(poetry_exact("1.2.3").as_deref(), Some("1.2.3"));
        assert_eq!(poetry_exact("== 2.0.0rc1").as_deref(), Some("2.0.0rc1"));
        for range in ["^1.2", "~1.2", ">=1.2", "1.*", "*", "1.2, <2", "===1.0"] {
            assert_eq!(poetry_exact(range), None, "{range}");
        }
    }

    #[test]
    fn cargo_exact_needs_a_full_version_after_equals() {
        assert_eq!(cargo_exact("= 1.2.3").as_deref(), Some("1.2.3"));
        assert_eq!(
            cargo_exact("=1.2.3-beta.1").as_deref(),
            Some("1.2.3-beta.1")
        );
        for range in [
            "1.2.3",
            ">=1.2.3",
            "=1.2",
            "=1.2.*",
            "=1.2.3, <2",
            "=1.2.3-beta.1, <2",
        ] {
            assert_eq!(cargo_exact(range), None, "{range}");
        }
    }

    #[test]
    fn git_ref_ignores_userinfo_at() {
        assert_eq!(git_ref("git+ssh://git@github.com/o/r.git"), None);
        assert_eq!(
            git_ref("git+ssh://git@github.com/o/r.git@v2").as_deref(),
            Some("@v2")
        );
    }
}
