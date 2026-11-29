//! #61 push 이벤트 병합과 멱등 키 (push-merge-v1).
//!
//! 순수 함수만 둔다. 계약과 사례는 `tests/fixtures/analysis/push-merge/`에 있다.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event<'a> {
    pub project: &'a str,
    pub branch: &'a str,
    pub sha: &'a str,
    pub received_at_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub debounce_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub project: String,
    pub branch: String,
    pub sha: String,
    pub merged_event_count: usize,
    pub idempotency_key: String,
    /// 같은 작업에서 덮어쓴 앞선 SHA. 순서를 유지하고 중복은 뺀다.
    pub superseded_shas: Vec<String>,
}

/// 같은 project와 branch의 이벤트를 debounce 창 안에서 묶어 작업을 만든다.
///
/// 창은 직전 이벤트부터 잰다. 작업의 대상은 묶인 이벤트 중 가장 나중 SHA다.
/// 멱등 키 `project|sha|pipeline_version`이 `existing_keys`에 있으면 작업을 만들지 않는다.
/// 결과 순서는 그룹이 처음 생긴 순서다.
pub fn merge(
    events: &[Event],
    pipeline_version: &str,
    existing_keys: &[&str],
    config: &Config,
) -> Vec<Job> {
    let mut sorted: Vec<Event> = events.to_vec();
    sorted.sort_by_key(|e| e.received_at_ms);

    let mut groups: Vec<Vec<Event>> = Vec::new();
    for event in sorted {
        let open = groups.iter_mut().rev().find(|g| {
            let last = g[g.len() - 1];
            last.project == event.project && last.branch == event.branch
        });
        match open {
            Some(group)
                if event.received_at_ms - group[group.len() - 1].received_at_ms
                    <= config.debounce_ms =>
            {
                group.push(event)
            }
            _ => groups.push(vec![event]),
        }
    }

    let mut emitted: Vec<String> = Vec::new();
    groups
        .iter()
        .filter_map(|group| {
            let last = group[group.len() - 1];
            let key = format!("{}|{}|{}", last.project, last.sha, pipeline_version);
            if existing_keys.contains(&key.as_str()) || emitted.contains(&key) {
                return None;
            }
            emitted.push(key.clone());
            let mut superseded: Vec<String> = Vec::new();
            for e in &group[..group.len() - 1] {
                if e.sha != last.sha && !superseded.iter().any(|s| s == e.sha) {
                    superseded.push(e.sha.to_string());
                }
            }
            Some(Job {
                project: last.project.to_string(),
                branch: last.branch.to_string(),
                sha: last.sha.to_string(),
                merged_event_count: group.len(),
                idempotency_key: key,
                superseded_shas: superseded,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const S1: &str = "1111111111111111111111111111111111111111";
    const S2: &str = "2222222222222222222222222222222222222222";
    const S3: &str = "3333333333333333333333333333333333333333";
    const S4: &str = "4444444444444444444444444444444444444444";
    const S5: &str = "5555555555555555555555555555555555555555";
    const PIPE: &str = "analysis-pipeline-2";

    fn ev(branch: &'static str, sha: &'static str, at: u64) -> Event<'static> {
        Event {
            project: "p1",
            branch,
            sha,
            received_at_ms: at,
        }
    }

    fn cfg() -> Config {
        Config {
            debounce_ms: 30_000,
        }
    }

    fn key(sha: &str, pipe: &str) -> String {
        format!("p1|{sha}|{pipe}")
    }

    #[test]
    fn burst_on_same_branch_merges_to_latest() {
        let jobs = merge(
            &[
                ev("main", S1, 0),
                ev("main", S2, 5000),
                ev("main", S3, 12000),
            ],
            PIPE,
            &[],
            &cfg(),
        );
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].sha, S3);
        assert_eq!(jobs[0].merged_event_count, 3);
        assert_eq!(jobs[0].idempotency_key, key(S3, PIPE));
        assert_eq!(
            jobs[0].superseded_shas,
            vec![S1.to_string(), S2.to_string()]
        );
    }

    #[test]
    fn pushes_beyond_debounce_stay_separate() {
        let jobs = merge(
            &[ev("main", S1, 0), ev("main", S2, 45_000)],
            PIPE,
            &[],
            &cfg(),
        );
        assert_eq!(jobs.len(), 2);
        assert!(
            jobs.iter()
                .all(|j| j.merged_event_count == 1 && j.superseded_shas.is_empty())
        );
    }

    #[test]
    fn different_branches_not_merged() {
        let jobs = merge(
            &[ev("main", S1, 0), ev("feature/search", S4, 1000)],
            PIPE,
            &[],
            &cfg(),
        );
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].branch, "main");
        assert_eq!(jobs[1].branch, "feature/search");
    }

    #[test]
    fn duplicate_delivery_is_idempotent() {
        let jobs = merge(
            &[ev("main", S1, 0), ev("main", S1, 2000)],
            PIPE,
            &[],
            &cfg(),
        );
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].merged_event_count, 2);
        assert!(jobs[0].superseded_shas.is_empty());
    }

    #[test]
    fn force_push_in_window_keeps_latest() {
        let jobs = merge(
            &[ev("main", S1, 0), ev("main", S5, 3000)],
            PIPE,
            &[],
            &cfg(),
        );
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].sha, S5);
        assert_eq!(jobs[0].superseded_shas, vec![S1.to_string()]);
    }

    #[test]
    fn same_sha_with_new_pipeline_is_new_job() {
        let existing = [key(S1, "analysis-pipeline-2")];
        let existing: Vec<&str> = existing.iter().map(|s| s.as_str()).collect();
        let jobs = merge(
            &[ev("main", S1, 0)],
            "analysis-pipeline-3",
            &existing,
            &cfg(),
        );
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].idempotency_key, key(S1, "analysis-pipeline-3"));
    }

    #[test]
    fn existing_key_with_same_pipeline_is_skipped() {
        let existing = [key(S1, PIPE)];
        let existing: Vec<&str> = existing.iter().map(|s| s.as_str()).collect();
        let jobs = merge(&[ev("main", S1, 0)], PIPE, &existing, &cfg());
        assert!(jobs.is_empty());
    }

    #[test]
    fn same_key_from_two_groups_in_one_call_emits_once() {
        let jobs = merge(
            &[ev("main", S1, 0), ev("main", S1, 45_000)],
            PIPE,
            &[],
            &cfg(),
        );
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].merged_event_count, 1);
        assert_eq!(jobs[0].idempotency_key, key(S1, PIPE));
    }
}
