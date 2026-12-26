//! 최초 분석의 manifest 단계 (#401). 작업 공간의 manifest·lockfile을 #35 inventory에 통과시킨
//! 뒤 #36 `manifest::extract`(manifest-v1)에 넘기고 단계 결과로 돌려준다.
//!
//! 파일 내용은 데이터로만 읽는다. 아무것도 실행하지 않고 symlink를 따라가지 않는다.
//! inventory가 가리는 secret 구간은 `masked_content`로 넘기므로 원문 secret은 결과에 없다.
//! 마스킹은 secret 형식과 개인정보 형식(이메일, 전화번호, 주민등록번호, #586)만 가리므로
//! lockfile의 `resolved` 버전은 그대로 남는다(통합 테스트로 고정).

use std::fs;
use std::io;
use std::path::Path;

use serde_json::Value;
use unfolding_domain::analysis::extraction::inventory::{
    Config, Entry, EntryType, ExcludeReason, Outcome, inventory,
};
use unfolding_domain::analysis::extraction::manifest::{
    CONTRACT_VERSION, Dependency, Manifest, SourceFile, Unsupported, UnsupportedReason, extract,
};

use crate::analysis_snapshots::StageResult;

pub const STAGE: &str = "manifest";
/// 단계 결과를 담는 snapshot 행의 한도(1 MiB)보다 작게 둔다.
pub const MAX_RESULT_BYTES: usize = 1_000_000;
pub(super) const MAX_FILE_BYTES: u64 = 1_048_576;
/// 이보다 깊은 디렉터리는 내려가지 않는다.
const MAX_DEPTH: usize = 32;
const SKIP_DIRS: [&str; 3] = [".git", "node_modules", "target"];

/// manifest 단계 결과와, 같은 추출의 타입 있는 manifest·의존성. 타입 있는 값은 저장하지 않고
/// job 안에서 기술 버전 연결(#402 `technology_versions`)에만 쓴다. JSON을 다시 읽지 않기 위해서다.
pub struct Extracted {
    pub stage: StageResult,
    pub manifests: Vec<Manifest>,
    pub dependencies: Vec<Dependency>,
}

#[derive(Debug)]
pub enum StageError {
    Io,
    /// 결과가 snapshot 행 한도를 넘는다. 잘라내지 않고 실패로 남긴다.
    TooLarge,
}

fn is_candidate(name: &str) -> bool {
    matches!(
        name,
        "package.json"
            | "package-lock.json"
            | "pnpm-lock.yaml"
            | "yarn.lock"
            | "Cargo.toml"
            | "Cargo.lock"
            | "go.mod"
            | "pyproject.toml"
            | "Pipfile"
            | "Pipfile.lock"
            | "poetry.lock"
            | "uv.lock"
    ) || (name.starts_with("requirements") && name.ends_with(".txt"))
}

pub(super) fn config() -> Config {
    Config {
        max_file_bytes: MAX_FILE_BYTES,
        user_exclude: vec![],
        vendor_dirs: ["node_modules", "vendor", "third_party", ".git", "target"]
            .map(String::from)
            .to_vec(),
        generated_patterns: vec!["dist/**".into(), "build/**".into()],
        secret_file_patterns: vec![
            ".env*".into(),
            "*.pem".into(),
            "*.key".into(),
            "id_rsa*".into(),
        ],
        binary_extensions: vec![],
    }
}

/// `keep(파일 이름)`이 참인 일반 파일의 저장소 상대 경로를 모은다. route 단계도 쓴다.
pub(super) fn collect(
    root: &Path,
    dir: &Path,
    depth: usize,
    keep: &dyn Fn(&str) -> bool,
    out: &mut Vec<String>,
) -> io::Result<()> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?; // symlink는 따라가지 않는다
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if kind.is_dir() {
            if !SKIP_DIRS.contains(&name) {
                collect(root, &entry.path(), depth + 1, keep, out)?;
            }
        } else if kind.is_file() && keep(name) {
            let path = entry.path();
            let rel = path.strip_prefix(root).ok().and_then(Path::to_str);
            if let Some(rel) = rel {
                out.push(rel.replace('\\', "/"));
            }
        }
    }
    Ok(())
}

fn note(path: String, reason: UnsupportedReason, detail: String) -> Unsupported {
    Unsupported {
        path,
        reason,
        detail: Some(detail),
    }
}

/// `root` 아래 manifest·lockfile에서 `manifest` 단계 결과를 만든다. 결과는
/// `{manifests, dependencies, unsupported}`다. inventory가 제외한 파일(크기 초과·secret 파일
/// 이름 등)과 읽지 못한 파일도 `unsupported`에 남기고 조용히 버리지 않는다. vendor·생성물
/// 디렉터리는 분석 대상이 아니라 남기지 않는다.
pub fn manifest_stage(root: &Path) -> Result<Extracted, StageError> {
    let mut paths = Vec::new();
    collect(root, root, 0, &is_candidate, &mut paths).map_err(|_| StageError::Io)?;
    paths.sort();
    let cfg = config();
    let mut contents: Vec<(String, String)> = Vec::new();
    let mut unsupported: Vec<Unsupported> = Vec::new();
    for path in paths {
        let full = root.join(&path);
        let size = fs::metadata(&full).map_err(|_| StageError::Io)?.len();
        let content = if size > MAX_FILE_BYTES {
            None
        } else {
            match String::from_utf8(fs::read(&full).map_err(|_| StageError::Io)?) {
                Ok(text) => Some(text),
                Err(_) => {
                    unsupported.push(note(
                        path,
                        UnsupportedReason::ParseError,
                        "not utf-8".into(),
                    ));
                    continue;
                }
            }
        };
        let entry = Entry {
            path: &path,
            size_bytes: size,
            entry_type: EntryType::File,
            content: content.as_deref(),
        };
        match inventory(&entry, &cfg) {
            Outcome::Include { masked_content, .. } => {
                contents.push((path, masked_content.as_str().to_owned()))
            }
            Outcome::Exclude(ExcludeReason::VendorDir | ExcludeReason::Generated) => {}
            Outcome::Exclude(reason) => {
                let detail = format!("excluded: {reason:?}");
                unsupported.push(note(path, UnsupportedReason::UnrecognizedEntry, detail));
            }
        }
    }
    let files: Vec<SourceFile> = contents
        .iter()
        .map(|(path, content)| SourceFile { path, content })
        .collect();
    let mut extraction = extract(&files);
    extraction.unsupported.extend(unsupported);
    let result: Value = serde_json::to_value(&extraction).map_err(|_| StageError::Io)?;
    if result.to_string().len() > MAX_RESULT_BYTES {
        return Err(StageError::TooLarge);
    }
    Ok(Extracted {
        stage: StageResult {
            stage: STAGE.into(),
            schema_version: CONTRACT_VERSION.into(),
            result,
        },
        manifests: extraction.manifests,
        dependencies: extraction.dependencies,
    })
}
