//! #411 파일 목록 단계(file-inventory-v1)와 두 목록의 비교.
//!
//! snapshot마다 작업 공간의 파일 경로와 git blob SHA를 남기고, 증분 분석은 기준선 snapshot의
//! 목록과 대상 SHA의 목록을 비교해 `added`·`modified`·`deleted`를 만든다(zaewc 2026-12-26, #411
//! 선택지 (c)). 이름 변경은 이전 경로 `deleted`와 새 경로 `added`로 나뉜다.
//!
//! 목록이 결과 상한을 넘으면 목록 대신 [`Omitted::TooLarge`]만 남는다. 목록이 없거나 생략된
//! 기준선은 비교할 수 없으므로 증분 분석은 전체 분석으로 넘긴다. 경로는 데이터로만 다룬다.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::impact::{Change, ChangeKind};

/// `analysis_snapshot_results.stage`.
pub const STAGE: &str = "file_inventory";
pub const CONTRACT_VERSION: &str = "file-inventory-v1";

/// 파일 하나. `blob_sha`는 git이 blob에 붙이는 SHA-1(`blob <길이>\0<내용>`)이다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub blob_sha: String,
}

/// 목록을 남기지 않은 이유.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Omitted {
    /// 목록이 단계 결과 상한을 넘었다.
    TooLarge,
}

/// 단계 결과. `files`와 `omitted` 중 하나만 있다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileInventory {
    pub file_count: usize,
    /// 경로순.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<FileEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omitted: Option<Omitted>,
}

impl FileInventory {
    /// 목록을 경로순으로 남긴다.
    pub fn listed(mut files: Vec<FileEntry>) -> Self {
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Self {
            file_count: files.len(),
            files: Some(files),
            omitted: None,
        }
    }

    /// 목록 없이 개수와 생략 이유만 남긴다.
    pub fn omitted(file_count: usize, reason: Omitted) -> Self {
        Self {
            file_count,
            files: None,
            omitted: Some(reason),
        }
    }

    /// 저장된 단계 결과에서 목록을 읽는다. 계약 버전이 다르거나, 형식이 맞지 않거나, 생략
    /// 표시만 있으면 `None`이다. 이때 비교할 수 없으므로 전체 분석으로 넘긴다.
    pub fn files_from(schema_version: &str, result: &Value) -> Option<Vec<FileEntry>> {
        if schema_version != CONTRACT_VERSION {
            return None;
        }
        let inventory = Self::deserialize(result).ok()?;
        match inventory {
            Self {
                files: Some(files),
                omitted: None,
                ..
            } => Some(files),
            _ => None,
        }
    }
}

/// 기준선 목록에서 대상 목록으로 바뀐 파일. 경로순이다. 이름 변경은 이전 경로 `Deleted`와 새
/// 경로 `Added`로 나온다. blob SHA가 같으면 바뀌지 않은 파일이다.
pub fn changes(baseline: &[FileEntry], target: &[FileEntry]) -> Vec<Change> {
    let before: BTreeMap<&str, &str> = baseline
        .iter()
        .map(|f| (f.path.as_str(), f.blob_sha.as_str()))
        .collect();
    let after: BTreeMap<&str, &str> = target
        .iter()
        .map(|f| (f.path.as_str(), f.blob_sha.as_str()))
        .collect();
    let mut out: BTreeMap<&str, ChangeKind> = BTreeMap::new();
    for (path, sha) in &after {
        match before.get(path) {
            None => {
                out.insert(path, ChangeKind::Added);
            }
            Some(old) if old != sha => {
                out.insert(path, ChangeKind::Modified);
            }
            Some(_) => {}
        }
    }
    for path in before.keys() {
        if !after.contains_key(path) {
            out.insert(path, ChangeKind::Deleted);
        }
    }
    out.into_iter()
        .map(|(path, change)| Change {
            path: path.to_owned(),
            change,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(path: &str, sha: &str) -> FileEntry {
        FileEntry {
            path: path.into(),
            blob_sha: sha.repeat(40),
        }
    }

    fn kinds(changes: &[Change]) -> Vec<(&str, ChangeKind)> {
        changes
            .iter()
            .map(|c| (c.path.as_str(), c.change))
            .collect()
    }

    #[test]
    fn added_modified_and_deleted_files_are_listed_in_path_order() {
        let baseline = [
            entry("src/a.ts", "a"),
            entry("src/b.ts", "b"),
            entry("src/c.ts", "c"),
        ];
        let target = [
            entry("src/a.ts", "a"),
            entry("src/b.ts", "2"),
            entry("src/d.ts", "d"),
        ];
        assert_eq!(
            kinds(&changes(&baseline, &target)),
            [
                ("src/b.ts", ChangeKind::Modified),
                ("src/c.ts", ChangeKind::Deleted),
                ("src/d.ts", ChangeKind::Added),
            ]
        );
    }

    #[test]
    fn a_rename_is_a_deleted_and_an_added_file() {
        let baseline = [entry("src/old.ts", "a")];
        let target = [entry("src/new.ts", "a")];
        assert_eq!(
            kinds(&changes(&baseline, &target)),
            [
                ("src/new.ts", ChangeKind::Added),
                ("src/old.ts", ChangeKind::Deleted),
            ]
        );
    }

    #[test]
    fn identical_lists_have_no_changes() {
        let files = [entry("a", "a"), entry("b", "b")];
        assert!(changes(&files, &files).is_empty());
    }

    #[test]
    fn a_listed_inventory_round_trips_and_is_sorted() {
        let inventory = FileInventory::listed(vec![entry("b", "b"), entry("a", "a")]);
        let value = serde_json::to_value(&inventory).unwrap();
        assert_eq!(value["file_count"], 2);
        assert_eq!(value["files"][0]["path"], "a");
        assert!(value.get("omitted").is_none());
        let files = FileInventory::files_from(CONTRACT_VERSION, &value).unwrap();
        assert_eq!(files, [entry("a", "a"), entry("b", "b")]);
    }

    #[test]
    fn an_omitted_missing_or_foreign_inventory_cannot_be_compared() {
        let omitted = serde_json::to_value(FileInventory::omitted(9, Omitted::TooLarge)).unwrap();
        assert_eq!(omitted, json!({"file_count": 9, "omitted": "too_large"}));
        assert_eq!(FileInventory::files_from(CONTRACT_VERSION, &omitted), None);
        let listed = serde_json::to_value(FileInventory::listed(vec![])).unwrap();
        assert_eq!(
            FileInventory::files_from("file-inventory-v0", &listed),
            None
        );
        assert_eq!(
            FileInventory::files_from(CONTRACT_VERSION, &json!({"files": "x"})),
            None
        );
    }
}
