//! 최초 분석의 route 단계 (#405). 작업 공간의 소스를 #35 inventory에 통과시키고 #37
//! `extract_all`로 한 번만 파싱해 #38 `detect_routes`에 넘긴 결과를 단계 결과로 돌려준다.
//!
//! 소스는 데이터로만 읽는다. 실행하지 않고 symlink를 따라가지 않으며 inventory가 가린
//! `masked_content`만 파서에 넘긴다. manifest 단계의 직접 의존성 이름을 `declared`로 받아
//! 선언만 있는 프레임워크가 `manifest_only`로 남게 한다.

use std::fs;
use std::io::Read;
use std::path::Path;

use serde_json::Value;
use unfolding_domain::analysis::extraction::graph::FileExtraction;
use unfolding_domain::analysis::extraction::inventory::{Entry, EntryType, Outcome, inventory};
use unfolding_domain::analysis::extraction::routes::{RouteFacts, RuleSet, detect_routes};
use unfolding_domain::analysis::interpretation::summary::SourceFile;

use super::manifest_stage::{MAX_FILE_BYTES, StageError, collect, config};
use super::syntax::{Limits, extract_all, language_for};
use crate::analysis_snapshots::StageResult;

pub const STAGE: &str = "routes";
/// 단계 결과를 담는 snapshot 행의 한도(1 MiB)보다 작게 둔다.
pub const MAX_RESULT_BYTES: usize = 1_000_000;

/// manifest 단계 결과에서 직접 의존성 `(manifest 경로, 이름)`을 뽑는다. lockfile에서만 보이는
/// 간접 의존성(`indirect`)은 선언이 아니므로 뺀다.
pub fn declared_from_manifest(manifest: &Value) -> Vec<(String, String)> {
    let Some(deps) = manifest["dependencies"].as_array() else {
        return Vec::new();
    };
    deps.iter()
        .filter(|d| d["scope"] != "indirect")
        .filter_map(|d| {
            Some((
                d["manifest_path"].as_str()?.to_owned(),
                d["name"].as_str()?.to_owned(),
            ))
        })
        .collect()
}

/// `root` 아래 소스에서 `routes` 단계 결과를 만든다. 결과는
/// `{routes, ignored, unsupported, frameworks}`다. 읽지 못했거나 inventory가 제외한 파일은
/// 파싱하지 않고 결과에도 남기지 않는다(문서 [미결정]). 파싱 문제는 규칙이 보는 범위에서 `unsupported`로 남는다.
pub fn route_stage(root: &Path, declared: &[(String, String)]) -> Result<StageResult, StageError> {
    routes_from(&extract_sources(root)?.parsed, declared)
}

/// 소스를 한 번 읽어 얻는 두 결과. `files`는 AI 단계(#500)로 보낼 마스킹된 소스이고, 파싱에 실패한
/// 파일도 들어간다. lockfile과 inventory가 제외한 파일은 들어가지 않는다.
pub(super) struct Sources {
    pub parsed: Vec<(FileExtraction, RouteFacts)>,
    pub files: Vec<SourceFile>,
}

/// git이 blob에 붙이는 SHA-1(`blob <길이>\0<내용>`). 압축 파일로 받은 작업 공간에는 blob SHA가
/// 없어 같은 방식으로 계산한다. 근거 참조와 요약 캐시 키가 이 값을 쓴다.
pub fn git_blob_sha(bytes: &[u8]) -> String {
    use aws_lc_rs::digest::{Context, SHA1_FOR_LEGACY_USE_ONLY};
    let mut context = Context::new(&SHA1_FOR_LEGACY_USE_ONLY);
    context.update(format!("blob {}\0", bytes.len()).as_bytes());
    context.update(bytes);
    context
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `root` 아래 소스를 inventory에 통과시키고 한 번만 파싱한다. route 단계와 graph 단계가 이 결과를
/// 함께 쓴다(#402 그래프 단계: 같은 소스를 두 번 파싱하지 않는다).
pub(super) fn extract_sources(root: &Path) -> Result<Sources, StageError> {
    let mut paths = Vec::new();
    collect(
        root,
        root,
        0,
        &|name| language_for(name).is_some(),
        &mut paths,
    )
    .map_err(|_| StageError::Io)?;
    paths.sort();
    let cfg = config();
    let mut parsed: Vec<(FileExtraction, RouteFacts)> = Vec::new();
    let mut files = Vec::new();
    for path in paths {
        let full = root.join(&path);
        let size = fs::metadata(&full).map_err(|_| StageError::Io)?.len();
        if size > MAX_FILE_BYTES {
            continue;
        }
        // 크기 확인 뒤 파일이 커져도 한도까지만 읽는다.
        let mut bytes = Vec::new();
        fs::File::open(&full)
            .and_then(|f| f.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|_| StageError::Io)?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            continue;
        }
        let blob_sha = git_blob_sha(&bytes);
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        let entry = Entry {
            path: &path,
            size_bytes: size,
            entry_type: EntryType::File,
            content: Some(&text),
        };
        let outcome = inventory(&entry, &cfg);
        if let Outcome::Include { masked_content, .. } = &outcome
            && let Some(extracted) = extract_all(&path, masked_content.as_str(), Limits::default())
        {
            parsed.push(extracted);
        }
        files.extend(SourceFile::from_inventory(&path, &blob_sha, outcome));
    }
    Ok(Sources { parsed, files })
}

/// 파싱한 파일에서 `routes` 단계 결과를 만든다.
pub(super) fn routes_from(
    files: &[(FileExtraction, RouteFacts)],
    declared: &[(String, String)],
) -> Result<StageResult, StageError> {
    let rules = RuleSet::builtin().map_err(|_| StageError::Io)?;
    let declared: Vec<(&str, &str)> = declared
        .iter()
        .map(|(manifest, name)| (manifest.as_str(), name.as_str()))
        .collect();
    let detection = detect_routes(&rules, files, &declared);
    let result: Value = serde_json::to_value(&detection).map_err(|_| StageError::Io)?;
    if result.to_string().len() > MAX_RESULT_BYTES {
        return Err(StageError::TooLarge);
    }
    Ok(StageResult {
        stage: STAGE.into(),
        schema_version: rules.contract_version,
        result,
    })
}

#[cfg(test)]
mod tests {
    use super::{declared_from_manifest, git_blob_sha};

    /// 기대값은 `git hash-object`가 낸 값이다.
    #[test]
    fn blob_sha_matches_git() {
        assert_eq!(
            git_blob_sha(b""),
            "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"
        );
        assert_eq!(
            git_blob_sha(b"hello\n"),
            "ce013625030ba8dba906f756967f9e9ca394464a"
        );
    }

    #[test]
    fn declared_keeps_direct_dependencies_only() {
        let manifest = serde_json::json!({"dependencies": [
            {"manifest_path": "package.json", "name": "express", "scope": "runtime"},
            {"manifest_path": "web/package.json", "name": "vite", "scope": "dev"},
            {"manifest_path": "package-lock.json", "name": "qs", "scope": "indirect"},
        ]});
        assert_eq!(
            declared_from_manifest(&manifest),
            vec![
                ("package.json".to_owned(), "express".to_owned()),
                ("web/package.json".to_owned(), "vite".to_owned()),
            ]
        );
        assert!(declared_from_manifest(&serde_json::json!({})).is_empty());
    }
}
