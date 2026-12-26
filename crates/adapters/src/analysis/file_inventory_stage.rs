//! 파일 목록 단계 (#411, file-inventory-v1). 작업 공간 파일의 경로와 git blob SHA를 남겨, 다음
//! 증분 분석이 기준선과 대상의 목록을 비교할 수 있게 한다.
//!
//! 범위는 graph 단계가 모듈 목록으로 쓰는 것과 같다: 모든 일반 파일이고 `.git`·`node_modules`·
//! `target` 디렉터리와 symlink는 빼며, 32단계보다 깊은 디렉터리와 UTF-8이 아닌 경로도 빠진다. 소스
//! 읽기가 건너뛰는 1 MB 초과·UTF-8 아닌 파일과 manifest·lock·설정 파일도 넣는다. inventory(#35)의
//! 사용자 제외와 secret 파일 이름은 내용의 hash도 남기지 않으려고 뺀다. 내용은 hash만 하고 해석하지
//! 않는다.
//!
//! 목록이 결과 상한을 넘어도 실패하지 않고 `omitted: "too_large"`만 남긴다(zaewc 2026-12-26,
//! <https://github.com/zaewc/unfolding/issues/411#issuecomment-8085769062>).

use std::fs;
use std::io::{self, Read};
use std::path::Path;

use unfolding_domain::analysis::extraction::inventory::{
    Entry, EntryType, ExcludeReason, Outcome, inventory,
};
use unfolding_domain::analysis::incremental::file_inventory::{
    CONTRACT_VERSION, FileEntry, FileInventory, Omitted, STAGE,
};

use super::manifest_stage::{MAX_RESULT_BYTES, StageError, collect, config};
use crate::analysis_snapshots::StageResult;

/// `root` 아래 파일 목록으로 `file_inventory` 단계 결과를 만든다. 크기 때문에 실패하지 않는다.
pub fn file_inventory_stage(root: &Path) -> Result<StageResult, StageError> {
    inventory_within(root, MAX_RESULT_BYTES)
}

fn inventory_within(root: &Path, max_result_bytes: usize) -> Result<StageResult, StageError> {
    let mut paths = Vec::new();
    collect(root, root, 0, &|_| true, &mut paths).map_err(|_| StageError::Io)?;
    let cfg = config();
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        if excluded(&path, &cfg) {
            continue;
        }
        let blob_sha = file_blob_sha(&root.join(&path)).map_err(|_| StageError::Io)?;
        files.push(FileEntry { path, blob_sha });
    }
    let count = files.len();
    let listed = FileInventory::listed(files);
    let result = serde_json::to_value(&listed).map_err(|_| StageError::Io)?;
    let result = if stored_len(&result.to_string(), count) > max_result_bytes {
        serde_json::to_value(FileInventory::omitted(count, Omitted::TooLarge))
            .map_err(|_| StageError::Io)?
    } else {
        result
    };
    Ok(StageResult {
        stage: STAGE.into(),
        schema_version: CONTRACT_VERSION.into(),
        result,
    })
}

/// DB 한도(`octet_length(result::text) <= 1048576`)는 jsonb의 텍스트 표현에 걸린다. jsonb는 `:`와
/// `,` 뒤에 공백을 하나씩 넣으므로 파일 하나에 네 바이트(`{"path": .., "blob_sha": ..}, `), 바깥
/// 객체에 세 바이트(`"file_count": `, `, "files": `)가 는다. 8은 바깥 몫에 여유를 둔 값이다.
/// **[확인]** 2026-12-26 로컬 PostgreSQL 16: 파일 둘인 목록의 압축 JSON 81바이트가 `::jsonb::text`로
/// 92바이트(4 × 2 + 3)가 된다.
fn stored_len(compact: &str, files: usize) -> usize {
    compact.len() + 4 * files + 8
}

/// inventory(#35)의 사용자 제외와 secret 파일 이름. 크기·vendor·생성물 규칙은 분석 입력을 고르는
/// 규칙이라 목록에는 쓰지 않는다(건너뛴 파일이 삭제로 보이지 않게).
fn excluded(path: &str, cfg: &unfolding_domain::analysis::extraction::inventory::Config) -> bool {
    let entry = Entry {
        path,
        size_bytes: 0,
        entry_type: EntryType::File,
        content: None,
    };
    matches!(
        inventory(&entry, cfg),
        Outcome::Exclude(ExcludeReason::UserExcluded | ExcludeReason::SecretFileName)
    )
}

/// 파일 전체의 git blob SHA. 크기 제한 없이 스트림으로 읽는다(작업 공간 크기는 소스 한도가 막는다).
/// 읽는 동안 길이가 바뀌면 오류다.
fn file_blob_sha(path: &Path) -> io::Result<String> {
    use aws_lc_rs::digest::{Context, SHA1_FOR_LEGACY_USE_ONLY};
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut context = Context::new(&SHA1_FOR_LEGACY_USE_ONLY);
    context.update(format!("blob {len}\0").as_bytes());
    let mut buf = vec![0u8; 64 * 1024];
    let mut read = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        read += n as u64;
        if read > len {
            break;
        }
        context.update(&buf[..n]);
    }
    if read != len {
        return Err(io::Error::other("file changed while hashing"));
    }
    Ok(context
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::route_stage::git_blob_sha;
    use crate::commit_source::SourceWorkspace;
    use unfolding_domain::analysis::incremental::file_inventory::changes;
    use unfolding_domain::analysis::incremental::impact::ChangeKind;

    /// 지워지는 임시 작업 공간.
    fn workspace(files: &[(&str, &[u8])]) -> SourceWorkspace {
        let ws = SourceWorkspace::create(&std::env::temp_dir()).unwrap();
        let root = ws.path();
        for (path, data) in files {
            let full = root.join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, data).unwrap();
        }
        ws
    }

    fn files(root: &Path) -> Vec<FileEntry> {
        let stage = file_inventory_stage(root).unwrap();
        assert_eq!(
            (stage.stage.as_str(), stage.schema_version.as_str()),
            (STAGE, CONTRACT_VERSION)
        );
        FileInventory::files_from(&stage.schema_version, &stage.result).expect("listed")
    }

    #[test]
    fn every_file_is_listed_with_its_git_blob_sha_except_secret_files() {
        let big = vec![b'a'; 1_048_577];
        let dir = workspace(&[
            ("src/main.ts", b"export const a = 1;\n"),
            ("package.json", b"{\"name\":\"x\"}"),
            ("pnpm-lock.yaml", b"lockfileVersion: 9\n"),
            ("tsconfig.json", b"{}"),
            ("assets/logo.png", &[0x89, b'P', b'N', b'G', 0xff, 0xfe]),
            ("data/big.json", &big),
            ("vendor/lib/x.go", b"package x\n"),
            (".env.local", b"FIXTURE_NOT_A_SECRET=1"),
            ("deploy/server.pem", b"fixture, not a key"),
            ("node_modules/left-pad/index.js", b"module.exports = 1;"),
            (".git/HEAD", b"ref: refs/heads/main\n"),
        ]);
        let listed = files(dir.path());
        let paths: Vec<&str> = listed.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "assets/logo.png",
                "data/big.json",
                "package.json",
                "pnpm-lock.yaml",
                "src/main.ts",
                "tsconfig.json",
                "vendor/lib/x.go",
            ]
        );
        assert_eq!(listed[4].blob_sha, git_blob_sha(b"export const a = 1;\n"));
        assert_eq!(listed[1].blob_sha, git_blob_sha(&big));
        // git hash-object로 확인한 값.
        let empty = workspace(&[("empty.txt", b"")]);
        assert_eq!(
            files(empty.path())[0].blob_sha,
            "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"
        );
    }

    #[test]
    fn a_file_grown_past_the_read_limit_is_modified_not_deleted() {
        let before = workspace(&[("src/data.ts", b"export const data = [];\n")]);
        let mut grown = b"export const data = [".to_vec();
        grown.resize(1_048_577, b' ');
        grown.extend_from_slice(b"];\n");
        let after = workspace(&[("src/data.ts", &grown)]);
        let changed = changes(&files(before.path()), &files(after.path()));
        assert_eq!(changed.len(), 1);
        assert_eq!(
            (changed[0].path.as_str(), changed[0].change),
            ("src/data.ts", ChangeKind::Modified)
        );
    }

    #[test]
    fn an_inventory_over_the_result_limit_keeps_only_the_omitted_marker() {
        let dir = workspace(&[("a.ts", b"a"), ("b.ts", b"b"), ("c.ts", b"c")]);
        let stage = inventory_within(dir.path(), 200).unwrap();
        assert_eq!(
            stage.result,
            serde_json::json!({"file_count": 3, "omitted": "too_large"})
        );
        assert_eq!(
            FileInventory::files_from(&stage.schema_version, &stage.result),
            None
        );
        let stage = inventory_within(dir.path(), MAX_RESULT_BYTES).unwrap();
        assert_eq!(stage.result["file_count"], 3);
        assert_eq!(stage.result["files"].as_array().unwrap().len(), 3);
    }
}
