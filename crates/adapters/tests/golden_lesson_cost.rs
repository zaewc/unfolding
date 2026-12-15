//! #52 완료 조건(레슨당 평균 크레딧) 측정.
//!
//! 골든 공개 저장소의 고정 commit에서 큐레이션 카탈로그와 겹치는 기술마다, 그 기술의 개념 전부로
//! 프로젝트 결합 레슨을 만들고 레슨 호출(수리 포함)의 정산 크레딧을 센다. 공용 개념 설명(#51)은
//! 사용자 간 캐시로 공유되므로 따로 센다. 근거는 골든 기술 근거의 줄 범위를 앞뒤로 넓힌 발췌다.
//! 기본 실행은 임시 저장소와 고정 응답으로 연결과 정산만 확인한다. 실제 측정은 무시된 테스트이며
//! JEB를 호출한다(외부 전송). 누적 비용이 2,000크레딧에 닿으면 멈춘다.
//! `UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED=true`, `UNFOLDING_JEB_EVAL_TOKEN`,
//! `UNFOLDING_GOLDEN_SOURCE`(골든 README의 고정 commit checkout 디렉터리)가 필요하다.
//! 모델은 `UNFOLDING_JEB_EVAL_MODEL`로 바꾼다. `UNFOLDING_LESSON_COST_RUNS`(기본 1)는 개념마다
//! 반복 횟수로 표본을 늘린다. 거절된 레슨의 사유는 잘라서 출력한다(공개 저장소 발췌만 인용된다).
//! `UNFOLDING_LESSON_COST_DUMP`에 디렉터리를 주면 레슨 본문을 JSON으로 저장해 품질을 사람이 검토한다.
//!
//! `cargo test -p unfolding-adapters --test golden_lesson_cost -- --ignored --nocapture`

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use unfolding_adapters::ai::{JEB_URL, Jeb};
use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::output::{OutputError, StageError};
use unfolding_domain::ai::*;
use unfolding_domain::analysis::extraction::inventory::{Config, Entry, EntryType};
use unfolding_domain::consent::{ConsentItem, Gate, TransferPermit};
use unfolding_domain::learning::catalog::seed;
use unfolding_domain::learning::explanation::{self, Explanation, ExplanationCache, Subject};
use unfolding_domain::learning::lesson::{self, Excerpt, LessonError, LessonInput};
use unfolding_domain::learning::path::{ModuleRole, PathModule};

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/golden");
// 근거 줄 앞뒤로 함께 보낼 줄 수.
const CONTEXT_LINES: u32 = 15;

// ai-architecture.md의 JEB 크레딧 공식(신규입력×0.001 + 캐시입력×0.0001 + 출력×0.03)을 백만 토큰당으로 적었다.
const JEB_PRICING: Pricing = Pricing {
    input: 1_000,
    cached_input: 100,
    output: 30_000,
};
// #43과 같은 측정 승인 조건: 2,000크레딧에 닿으면 다음 개념을 호출하지 않고 보고한다.
const BUDGET_MICRO_CREDITS: u64 = 2_000 * 1_000_000;

/// 정산된 비용을 더한다. 값을 모르는 호출은 따로 센다.
#[derive(Default)]
struct Tally {
    micro_credits: AtomicU64,
    unknown: AtomicU64,
}

impl UsageLedger for Tally {
    async fn begin(&self, _: &CallStart, _: Limits) -> Result<(), BeginError> {
        Ok(())
    }

    async fn settle(&self, record: UsageRecord) -> Result<(), LedgerError> {
        match record.micro_credits {
            Some(cost) => self.micro_credits.fetch_add(cost, Ordering::Relaxed),
            None => self.unknown.fetch_add(1, Ordering::Relaxed),
        };
        Ok(())
    }
}

impl Tally {
    fn spent(&self) -> u64 {
        self.micro_credits.load(Ordering::Relaxed)
    }
}

/// 개념마다 새로 설명을 만들어 설명 비용도 한 번씩 센다.
struct NoCache;

impl ExplanationCache for NoCache {
    async fn get(
        &self,
        _: &explanation::ExplanationKey,
    ) -> Result<Option<Explanation>, explanation::CacheError> {
        Ok(None)
    }

    async fn put(
        &self,
        _: &explanation::ExplanationKey,
        _: &Explanation,
    ) -> Result<(), explanation::CacheError> {
        Ok(())
    }
}

/// 정해 둔 응답을 호출 순서대로 돌려준다.
struct Fixed(Mutex<Vec<String>>);

impl Provider for Fixed {
    async fn complete(&self, _: &ChatRequest) -> Result<Completion, ProviderError> {
        Ok(Completion {
            content: self.0.lock().expect("응답 목록").remove(0),
            usage: Usage {
                prompt_tokens: 1,
                cached_tokens: 0,
                completion_tokens: 1,
            },
        })
    }
}

fn config() -> Config {
    Config {
        max_file_bytes: 1_048_576,
        user_exclude: vec![],
        vendor_dirs: vec!["node_modules".into(), "vendor".into(), "third_party".into()],
        generated_patterns: vec!["dist/**".into(), "build/**".into(), "*.min.js".into()],
        secret_file_patterns: vec![
            ".env*".into(),
            "*.pem".into(),
            "*.key".into(),
            "id_rsa*".into(),
        ],
        binary_extensions: vec![
            ".png".into(),
            ".jpg".into(),
            ".gif".into(),
            ".pdf".into(),
            ".zip".into(),
        ],
    }
}

/// 골든 근거 `경로:시작[-끝][#표시]`의 경로와 줄 범위.
fn parse_evidence(reference: &str) -> (&str, u32, u32) {
    let located = reference.split('#').next().expect("근거");
    let (path, range) = located.rsplit_once(':').expect("경로:줄");
    let (start, end) = range.split_once('-').unwrap_or((range, range));
    (
        path,
        start.parse().expect("시작 줄"),
        end.parse().expect("끝 줄"),
    )
}

/// 근거 줄 범위를 앞뒤로 넓혀 마스킹한 소스에서 자른다. inventory가 빼는 파일은 건너뛴다.
fn excerpts(root: &Path, evidence: &[String]) -> Vec<Excerpt> {
    let config = config();
    evidence
        .iter()
        .filter_map(|reference| {
            let (path, start, end) = parse_evidence(reference);
            let content = std::fs::read_to_string(root.join(path)).expect("근거 파일 읽기");
            let last = content.lines().count() as u32;
            let lines = (
                start.saturating_sub(CONTEXT_LINES).max(1),
                (end + CONTEXT_LINES).min(last),
            );
            let entry = Entry {
                path,
                size_bytes: content.len() as u64,
                entry_type: EntryType::File,
                content: Some(&content),
            };
            Excerpt::from_inventory(&entry, &config, lines)
        })
        .collect()
}

/// 개념 하나의 비용.
struct Cost {
    concept: String,
    lesson: u64,
    explanation: u64,
    published: bool,
}

/// 골든 기술 근거로 카탈로그 개념마다 설명과 레슨을 만들고 개념별 비용을 돌려준다.
async fn measure(
    provider: &impl Provider,
    root: &Path,
    snapshot: &str,
    technologies: &[(String, Vec<String>)],
    model: &str,
    runs: usize,
    dump: Option<&Path>,
) -> Vec<Cost> {
    let catalog = seed().expect("카탈로그");
    let lessons = Tally::default();
    let explanations = Tally::default();
    let limits = Limits {
        daily_micro_credits: u64::MAX,
        concurrent_calls: 1,
        margin_percent: 0,
        user_daily_micro_credits: None,
    };
    let explain_settings = explanation::Settings {
        model: model.into(),
        max_tokens: 4_000,
        enable_thinking: false,
        timeout: Duration::from_secs(180),
    };
    let lesson_settings = lesson::Settings {
        model: model.into(),
        max_tokens: 8_000,
        enable_thinking: false,
        timeout: Duration::from_secs(180),
        max_excerpt_bytes: 20_000,
    };
    let mut costs = Vec::new();
    for (name, evidence) in technologies {
        let technology = name.to_lowercase();
        let found = excerpts(root, evidence);
        for (concept, run) in catalog
            .concepts()
            .filter(|c| c.technology == technology)
            .flat_map(|c| (0..runs).map(move |run| (c, run)))
        {
            let spent = lessons.spent() + explanations.spent();
            assert!(
                spent < BUDGET_MICRO_CREDITS,
                "2,000크레딧에 닿아 {}부터 멈춘다: {spent} micro-credits",
                concept.id
            );
            let call_id = format!("golden-lesson-{}-{run}", concept.id);
            let context = CallContext {
                permit: PERMIT,
                account: "eval",
                service: "golden-lesson-cost",
                call_id: &call_id,
                job_id: &call_id,
                user_id: None,
                project_id: None,
                pricing: JEB_PRICING,
                limits,
            };
            let subject =
                Subject::from_catalog(&catalog, &concept.id, None).expect("큐레이션 개념");
            let before = explanations.spent();
            let explained = explanation::explain(
                provider,
                &explanations,
                &NoCache,
                context,
                &explain_settings,
                &subject,
            )
            .await
            .expect("공용 설명");
            let explanation_cost = explanations.spent() - before;
            let module = PathModule {
                concept: concept.id.clone(),
                role: ModuleRole::Evidenced,
                evidence: evidence.clone(),
                prerequisites: concept.prerequisites.clone(),
            };
            let lesson_call = format!("{call_id}-lesson");
            let before = lessons.spent();
            let draft = lesson::generate(
                provider,
                &lessons,
                CallContext {
                    call_id: &lesson_call,
                    ..context
                },
                &lesson_settings,
                LessonInput {
                    snapshot_sha: snapshot,
                    concept,
                    module: &module,
                    explanation: &explained.explanation,
                    excerpts: &found,
                },
            )
            .await;
            let cost = Cost {
                concept: concept.id.clone(),
                lesson: lessons.spent() - before,
                explanation: explanation_cost,
                published: draft.is_ok(),
            };
            // 거절된 레슨도 쓴 크레딧은 비용이므로 멈추지 않고 센다.
            let outcome = match &draft {
                Ok(draft) => format!(
                    "minutes={} references={}",
                    draft.lesson.minutes,
                    draft.references.len()
                ),
                Err(LessonError::Stage(StageError::Output(
                    OutputError::Rejected(reason) | OutputError::Invalid(reason),
                ))) => {
                    let reason: String = reason.chars().take(300).collect();
                    format!("rejected reason={reason:?}")
                }
                Err(error) => format!("rejected={error:?}"),
            };
            if let (Some(dir), Ok(draft)) = (dump, &draft) {
                let body = serde_json::to_string_pretty(&draft.lesson).expect("레슨 JSON");
                std::fs::write(dir.join(format!("{}-{run}.json", concept.id)), body)
                    .expect("레슨 저장");
            }
            println!(
                "{}: {outcome} lesson_micro_credits={} explanation_micro_credits={} unknown_charges={}",
                cost.concept,
                cost.lesson,
                cost.explanation,
                lessons.unknown.load(Ordering::Relaxed)
                    + explanations.unknown.load(Ordering::Relaxed),
            );
            costs.push(cost);
        }
    }
    costs
}

fn average(values: impl Iterator<Item = u64>, count: usize) -> f64 {
    values.sum::<u64>() as f64 / count as f64 / 1_000_000.0
}

fn git(source: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(source)
        .args(args)
        .output()
        .expect("git 실행");
    assert!(
        output.status.success(),
        "git {args:?} 실패: {}",
        source.display()
    );
    String::from_utf8(output.stdout).expect("git 출력")
}

#[tokio::test]
async fn synthetic_lesson_costs_count_lesson_and_explanation_apart() {
    let root = std::env::temp_dir().join(format!("golden-lesson-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("임시 디렉터리");
    let source: String = (1..=40)
        .map(|n| format!("export const v{n} = {n};\n"))
        .collect();
    std::fs::write(root.join("store.js"), source).expect("파일 쓰기");

    let explanation = serde_json::json!({
        "summary": "모듈은 코드를 나눈다.", "body": "설명", "key_points": ["export"],
    });
    let section = |step: &str, references: &[&str]| serde_json::json!({ "step": step, "body": "본문", "references": references });
    let reply = serde_json::json!({ "minutes": 5, "sections": [
        section("discover", &[]),
        section("understand", &["store.js:10-12"]),
        section("practice", &[]),
        section("apply", &["store.js:1-3"]),
        section("review", &[]),
    ]});
    // 근거 10줄을 앞뒤 15줄로 넓혀 1-25가 되고, 그 안의 인용만 통과한다.
    assert_eq!(
        excerpts(&root, &["store.js:10#export const".into()])[0].reference(),
        "store.js:1-25"
    );
    // javascript 개념(js.modules, js.async)마다 설명 1회 + 레슨 1회.
    let (explanation, reply) = (explanation.to_string(), reply.to_string());
    let replies = vec![explanation.clone(), reply.clone(), explanation, reply];
    let costs = measure(
        &Fixed(Mutex::new(replies)),
        &root,
        "synthetic",
        &[("JavaScript".into(), vec!["store.js:10#export const".into()])],
        "model",
        1,
        None,
    )
    .await;
    let concepts: Vec<_> = costs.iter().map(|c| c.concept.as_str()).collect();
    assert_eq!(concepts, ["js.async", "js.modules"]);
    // 고정 응답의 토큰(입력 1, 출력 1)이 호출마다 JEB 단가로 정산된다.
    assert!(
        costs
            .iter()
            .all(|c| c.published && c.lesson == 31_000 && c.explanation == 31_000)
    );
    assert_eq!(average(costs.iter().map(|c| c.lesson), costs.len()), 0.031);
    std::fs::remove_dir_all(&root).expect("임시 디렉터리 정리");
}

#[tokio::test]
#[ignore = "JEB를 호출한다. 모듈 문서 참고"]
async fn report_average_lesson_credits() {
    assert_eq!(
        std::env::var("UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED").as_deref(),
        Ok("true"),
        "외부 AI 전송이 꺼져 있다"
    );
    let token = std::env::var("UNFOLDING_JEB_EVAL_TOKEN").expect("UNFOLDING_JEB_EVAL_TOKEN");
    let checkouts =
        PathBuf::from(std::env::var("UNFOLDING_GOLDEN_SOURCE").expect("UNFOLDING_GOLDEN_SOURCE"));
    let model = std::env::var("UNFOLDING_JEB_EVAL_MODEL").unwrap_or_else(|_| "flash-next".into());
    let runs: usize = std::env::var("UNFOLDING_LESSON_COST_RUNS")
        .map(|v| v.parse().expect("UNFOLDING_LESSON_COST_RUNS"))
        .unwrap_or(1)
        .max(1);
    let dump = std::env::var("UNFOLDING_LESSON_COST_DUMP")
        .ok()
        .map(PathBuf::from);
    if let Some(dir) = &dump {
        std::fs::create_dir_all(dir).expect("저장 디렉터리");
    }
    let provider = Jeb::new(
        unfolding_adapters::github_oauth::http_client().expect("HTTP 클라이언트"),
        JEB_URL,
        token,
    );

    let mut costs = Vec::new();
    // 승인 범위는 공개 저장소의 고정 commit뿐이다. 합성 사례는 건너뛴다.
    for name in [
        "files-to-prompt",
        "golang-gin-realworld",
        "react-redux-realworld",
    ] {
        let golden: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(Path::new(GOLDEN).join(format!("{name}.json")))
                .expect("골든 읽기"),
        )
        .expect("골든 JSON");
        let commit = golden["commit"].as_str().expect("골든 commit");
        let source = checkouts.join(name);
        assert_eq!(
            git(&source, &["rev-parse", "HEAD"]).trim(),
            commit,
            "{name}"
        );
        assert!(
            git(&source, &["status", "--porcelain"]).is_empty(),
            "{name}: 변경이 있다"
        );
        let technologies: Vec<(String, Vec<String>)> = (golden["technologies"].as_array())
            .expect("골든 기술")
            .iter()
            .map(|tech| {
                let evidence = tech["evidence"].as_array().expect("기술 근거");
                (
                    tech["name"].as_str().expect("기술 이름").into(),
                    evidence
                        .iter()
                        .map(|e| e.as_str().expect("근거").into())
                        .collect(),
                )
            })
            .collect();
        costs.extend(
            measure(
                &provider,
                &source,
                commit,
                &technologies,
                &model,
                runs,
                dump.as_deref(),
            )
            .await,
        );
    }
    assert!(!costs.is_empty(), "카탈로그와 겹치는 골든 기술이 없다");
    let published = costs.iter().filter(|c| c.published).count();
    println!(
        "lessons={} published={published} average_lesson_credits={:.3} credits_per_published_lesson={:.3} average_explanation_credits={:.3}",
        costs.len(),
        average(costs.iter().map(|c| c.lesson), costs.len()),
        // 거절된 레슨의 비용까지 게시된 레슨이 떠안는다.
        average(costs.iter().map(|c| c.lesson), published),
        average(costs.iter().map(|c| c.explanation), costs.len()),
    );
}

const GATE: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: false,
};
const PERMIT: TransferPermit = GATE.permit_synthetic(ConsentItem::AiText).unwrap();
