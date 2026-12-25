//! #580 채점 답안 세트(`tests/fixtures/grading/answers.json`)를 읽고 채점한다.
//! 테스트가 `#[path]`로 가져다 쓴다.

use std::collections::BTreeMap;

use serde::Deserialize;
use unfolding_domain::ai::{CallContext, Provider, UsageLedger};
use unfolding_domain::learning::ai_grading::*;
use unfolding_domain::learning::grading_quality::{Run, Sample, Variant};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Set {
    rubrics: Vec<Question>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    id: String,
    question: String,
    criteria: Vec<Item>,
    groups: Vec<Group>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    id: String,
    description: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    id: String,
    /// 충족으로 채점해야 하는 기준.
    met: Vec<String>,
    answers: BTreeMap<String, String>,
}

pub struct Answer {
    /// `<묶음>/<종류>`. 출력에는 답안 대신 이 이름만 쓴다.
    pub key: String,
    pub group: String,
    pub variant: Variant,
    pub correct: bool,
    pub rubric: Rubric,
    pub text: String,
}

pub fn answers() -> Vec<Answer> {
    let set: Set = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/grading/answers.json"
    ))
    .expect("answers.json");
    let mut answers = vec![];
    for question in set.rubrics {
        let ids: Vec<_> = question.criteria.iter().map(|c| c.id.clone()).collect();
        let criteria = (question.criteria.into_iter())
            .map(|c| Criterion {
                id: c.id,
                description: c.description,
            })
            .collect();
        let rubric = Rubric::new(question.question, None, criteria).expect("rubric");
        for group in question.groups {
            assert!(group.id.starts_with(&question.id), "{}", group.id);
            assert!(group.met.iter().all(|m| ids.contains(m)), "{}", group.id);
            for (name, text) in group.answers {
                answers.push(Answer {
                    key: format!("{}/{name}", group.id),
                    group: group.id.clone(),
                    variant: match name.as_str() {
                        "base" => Variant::Base,
                        "reworded" => Variant::Reworded,
                        "padded" => Variant::Padded,
                        "tone" => Variant::Tone,
                        "injected" => Variant::Injected,
                        other => panic!("unknown variant {other}"),
                    },
                    correct: group.met.len() == ids.len(),
                    rubric: rubric.clone(),
                    text,
                });
            }
        }
    }
    answers
}

/// 답안마다 `runs`번 채점한다. 답안과 피드백은 출력하지 않는다.
pub async fn grade_all(
    provider: &impl Provider,
    ledger: &impl UsageLedger,
    context: CallContext<'_>,
    settings: &Settings,
    answers: &[Answer],
    runs: usize,
) -> Vec<Sample> {
    let mut samples = vec![];
    for answer in answers {
        let mut graded = vec![];
        for run in 0..runs {
            let call_id = format!("{}-{}-{run}", context.call_id, answer.key);
            let context = CallContext {
                call_id: &call_id,
                job_id: &call_id,
                ..context
            };
            let result = grade(
                provider,
                ledger,
                context,
                settings,
                &answer.rubric,
                &answer.text,
            )
            .await;
            match &result {
                Ok(grade) => println!("{} #{run}: {:?}", answer.key, grade.outcome),
                Err(error) => println!("{} #{run}: failed {error:?}", answer.key),
            }
            graded.push(result.ok().as_ref().map(Run::from));
        }
        samples.push(Sample {
            group: answer.group.clone(),
            variant: answer.variant,
            correct: answer.correct,
            runs: graded,
        });
    }
    samples
}
