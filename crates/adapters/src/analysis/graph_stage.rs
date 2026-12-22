//! 최초 분석의 graph 단계 (#402). route 단계와 같은 파싱 결과로 #37 모듈 그래프를 만든다.
//!
//! 그래프는 저장하지 않는다. job 안에서만 쓰고(#114 합의 전까지 결과 스키마를 늘리지 않는다),
//! 이후 단계(#43·#44 입력, `technology_versions`)가 메모리에서 받는다. 소스는 데이터로만 읽는다.

use std::fs;
use std::io::Read;
use std::path::Path;

use unfolding_domain::analysis::extraction::graph::{
    ModuleGraph, build_graph_with_go_module, go_module_path,
};
use unfolding_domain::analysis::interpretation::summary::SourceFile;

use super::manifest_stage::{MAX_FILE_BYTES, StageError, collect};
use super::route_stage::{extract_sources, routes_from};
use crate::analysis_snapshots::StageResult;

/// 소스 한 번의 읽기·파싱으로 만든 route 단계 결과, 모듈 그래프, AI 단계로 보낼 마스킹된 소스.
pub struct Parsed {
    pub routes: StageResult,
    pub graph: ModuleGraph,
    /// 경로 순. 저장하지 않고 job 안에서만 쓴다(#500).
    pub files: Vec<SourceFile>,
}

/// route 단계 결과와 모듈 그래프를 소스 한 번의 파싱으로 만든다.
pub fn routes_and_graph(root: &Path, declared: &[(String, String)]) -> Result<Parsed, StageError> {
    let sources = extract_sources(root)?;
    let routes = routes_from(&sources.parsed, declared)?;
    let extracted: Vec<_> = sources.parsed.into_iter().map(|(file, _)| file).collect();
    Ok(Parsed {
        routes,
        graph: graph_of(root, &extracted)?,
        files: sources.files,
    })
}

/// 파싱한 파일로 그래프를 만든다. inventory는 파싱하지 않은 파일(CSS·JSON 등)도 import 대상이
/// 될 수 있어 작업 공간의 모든 일반 파일 경로를 쓴다. 경로만 쓰고 내용은 읽지 않는다.
fn graph_of(
    root: &Path,
    extracted: &[unfolding_domain::analysis::extraction::graph::FileExtraction],
) -> Result<ModuleGraph, StageError> {
    let mut paths = Vec::new();
    collect(root, root, 0, &|_| true, &mut paths).map_err(|_| StageError::Io)?;
    paths.sort();
    let inventory: Vec<&str> = paths.iter().map(String::as_str).collect();
    let go_module = root_go_module(root)?;
    Ok(build_graph_with_go_module(
        extracted,
        &inventory,
        go_module.as_deref(),
    ))
}

/// 루트 `go.mod`의 module 경로. 없거나 한도를 넘거나 UTF-8이 아니면 `None`이다(휴리스틱으로 돌아간다).
fn root_go_module(root: &Path) -> Result<Option<String>, StageError> {
    let path = root.join("go.mod");
    let mut file = match fs::File::open(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(StageError::Io),
    };
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| StageError::Io)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Ok(None);
    }
    Ok(String::from_utf8(bytes)
        .ok()
        .and_then(|text| go_module_path(&text)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::route_stage::route_stage;

    const FIXTURES: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/analysis/graph"
    );

    #[test]
    fn routes_match_the_standalone_route_stage() {
        let root = Path::new(FIXTURES).join("ts");
        let routes = routes_and_graph(&root, &[]).expect("stage").routes;
        let alone = route_stage(&root, &[]).expect("route stage");
        assert_eq!(routes.stage, alone.stage);
        assert_eq!(routes.schema_version, alone.schema_version);
        assert_eq!(routes.result, alone.result);
    }

    #[test]
    fn graph_matches_the_expected_fixture_edges_and_externals() {
        let expected: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(format!("{FIXTURES}/expected.json")).expect("expected.json"),
        )
        .expect("json");
        for name in ["ts", "python", "rust"] {
            let graph = routes_and_graph(&Path::new(FIXTURES).join(name), &[])
                .expect(name)
                .graph;
            let graph = serde_json::to_value(&graph).expect("serialize");
            let want = &expected["projects"][name];
            for key in ["edges", "external"] {
                assert_eq!(sorted(&graph[key]), sorted(&want[key]), "{name} {key}");
            }
        }
    }

    fn sorted(value: &serde_json::Value) -> Vec<String> {
        let mut items: Vec<String> = value
            .as_array()
            .map(|a| a.iter().map(ToString::to_string).collect())
            .unwrap_or_default();
        items.sort();
        items
    }

    #[test]
    fn every_readable_source_file_is_kept_for_the_ai_stages() {
        for (name, count) in [("ts", 4), ("python", 4)] {
            let parsed = routes_and_graph(&Path::new(FIXTURES).join(name), &[]).expect(name);
            assert_eq!(parsed.files.len(), count, "{name}");
        }
    }
}
