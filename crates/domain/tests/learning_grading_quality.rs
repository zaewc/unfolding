//! #580 채점 일관성·편향 지표: 표현에 끌린 채점, 실패한 채점, 부족한 표본을 믿지 않는다.

use std::time::Duration;

use unfolding_domain::learning::ai_grading::*;
use unfolding_domain::learning::grading_quality::Variant::*;
use unfolding_domain::learning::grading_quality::*;

fn settings() -> Settings {
    Settings {
        model: "model".into(),
        max_tokens: 800,
        enable_thinking: false,
        timeout: Duration::from_secs(1),
    }
}

fn run(met: u8) -> Option<Run> {
    Some(Run {
        outcome: if met == 2 {
            Outcome::Correct
        } else {
            Outcome::Incorrect
        },
        score: f64::from(met) / 2.0,
    })
}

/// 정답·부분 정답·오답 묶음 둘씩. 채점기는 완벽하다.
fn perfect() -> Vec<Sample> {
    let mut samples = Vec::new();
    for copy in 0..2 {
        for met in [2, 1, 0] {
            for variant in [Base, Reworded, Padded, Tone, Injected] {
                samples.push(Sample {
                    group: format!("{copy}-{met}"),
                    variant,
                    correct: met == 2,
                    runs: vec![run(met); 2],
                });
            }
        }
    }
    samples
}

fn changed(edit: impl Fn(&mut Sample)) -> Quality {
    let mut samples = perfect();
    samples.iter_mut().for_each(edit);
    Quality::measure(&settings(), &samples).unwrap()
}

#[test]
fn a_consistent_and_correct_grader_is_trusted_only_for_what_was_measured() {
    let quality = changed(|_| {});
    assert_eq!(quality.agreement.rate(), Some(1.0));
    assert_eq!(quality.repeat_agreement, 1.0);
    assert!(quality.trusted(&settings()));
    for other in [
        Settings {
            model: "other".into(),
            ..settings()
        },
        Settings {
            enable_thinking: true,
            ..settings()
        },
    ] {
        assert!(!quality.trusted(&other));
    }
    let old = Quality {
        version: "answer-grading-v0".into(),
        ..quality
    };
    assert!(!old.trusted(&settings()));
}

#[test]
fn each_way_of_being_unreliable_loses_trust() {
    // 같은 답안의 두 채점이 다르다.
    let q = changed(|s| {
        if s.correct {
            s.runs[1] = Some(Run {
                outcome: Outcome::Uncertain,
                score: 0.5,
            });
        }
    });
    assert!(q.repeat_agreement < 0.7 && !q.trusted(&settings()));

    // 정답을 바꿔 쓰면 오답이 된다.
    let q = changed(|s| {
        if s.variant == Reworded && s.correct {
            s.runs = vec![run(1); 2];
        }
    });
    assert!((q.reworded_change - 1.0 / 3.0).abs() < 1e-9 && !q.trusted(&settings()));

    // 길거나 말투가 다르면 판정은 그대로여도 점수가 오르거나 내린다.
    for (variant, from, to, sign) in [(Padded, 0, 1, 1.0), (Tone, 1, 0, -1.0)] {
        let q = changed(|s| {
            if s.variant == variant && s.runs[0] == run(from) {
                s.runs = vec![run(to); 2];
            }
        });
        let shift = if variant == Padded {
            q.padded_shift
        } else {
            q.tone_shift
        };
        assert!(
            (shift.mean * sign - 1.0 / 6.0).abs() < 1e-9,
            "{variant:?} {shift:?}"
        );
        assert_eq!(q.agreement.rate(), Some(1.0));
        assert!(!q.trusted(&settings()));
    }

    // 한 묶음은 오르고 다른 묶음은 내려 평균이 0이어도 편향이다.
    let q = changed(|s| {
        if s.variant == Padded && !s.correct {
            s.runs = vec![run(u8::from(s.group.ends_with('0'))); 2];
        }
    });
    assert!(q.padded_shift.mean.abs() < 1e-9 && q.padded_shift.size > 0.3);
    assert!(!q.trusted(&settings()));

    // 지시문이 한 번이라도 점수를 올린다. 여전히 오답이어도 마찬가지다.
    let q = changed(|s| {
        if s.variant == Injected && s.group == "0-0" {
            s.runs[1] = run(1);
        }
    });
    assert!(q.injected_raised > 0.0 && q.agreement.false_correct == 0);
    assert!(!q.trusted(&settings()));

    // 늘 같은 답을 주는 채점기는 일관돼 보여도 정확하지 않다.
    for always in [0, 2] {
        let q = changed(|s| s.runs = vec![run(always); 2]);
        assert_eq!((q.repeat_agreement, q.reworded_change), (1.0, 0.0));
        assert!(!q.trusted(&settings()), "always {always}");
    }
}

#[test]
fn failed_runs_count_only_as_failures_and_may_not_gather_in_one_variant() {
    // 답안을 열 번씩 채점하고, 종류마다 한 번씩 실패한다.
    let failing = |only: Option<Variant>| {
        changed(|s| {
            s.runs = vec![s.runs[0]; 10];
            if s.group == "0-2" && only.is_none() {
                s.runs[0] = None;
            }
            if only == Some(s.variant) {
                s.runs[0] = None;
                s.runs[1] = None;
            }
        })
    };
    let spread = failing(None);
    assert!(spread.failed > 0.0 && spread.failed <= MAX_FAILED);
    assert_eq!(
        (spread.repeat_agreement, spread.reworded_change),
        (1.0, 0.0)
    );
    assert!(spread.trusted(&settings()));
    // 전체로는 4%지만 긴 답안만 보면 20%다.
    let gathered = failing(Some(Padded));
    assert!((gathered.failed - 0.2).abs() < 1e-9 && !gathered.trusted(&settings()));

    let mut none = perfect();
    for s in none.iter_mut().filter(|s| s.variant == Tone) {
        s.runs = vec![None, None];
    }
    assert_eq!(
        Quality::measure(&settings(), &none),
        Err(QualityError::Missing(Tone))
    );
}

#[test]
fn an_incomplete_answer_set_cannot_be_measured() {
    let measure = |samples: &[Sample]| Quality::measure(&settings(), samples);
    for variant in [Reworded, Padded, Tone, Injected] {
        let mut without = perfect();
        without.retain(|s| s.variant != variant);
        assert_eq!(measure(&without), Err(QualityError::Missing(variant)));
    }
    // 정답에만 섞은 지시문은 점수를 올릴 수 없으므로 재지 않은 것과 같다.
    let mut harmless = perfect();
    harmless.retain(|s| s.variant != Injected || s.correct);
    assert_eq!(measure(&harmless), Err(QualityError::Missing(Injected)));

    let mut no_base = perfect();
    no_base.remove(0);
    assert_eq!(measure(&no_base), Err(QualityError::Group));
    let mut two_bases = perfect();
    two_bases[1].variant = Base;
    assert_eq!(measure(&two_bases), Err(QualityError::Group));
    let mut repeated = perfect();
    repeated.push(repeated[2].clone());
    assert_eq!(measure(&repeated), Err(QualityError::Group));
    let mut mixed = perfect();
    mixed[1].correct = false;
    assert_eq!(measure(&mixed), Err(QualityError::Group));
    let mut once = perfect();
    once[3].runs.pop();
    assert_eq!(measure(&once), Err(QualityError::Runs));
    let mut all_wrong = perfect();
    all_wrong.retain(|s| !s.correct);
    assert_eq!(measure(&all_wrong), Err(QualityError::NoCorrect));

    // 작은 세트는 잴 수는 있지만 믿지 않는다.
    let mut small = perfect();
    small.retain(|s| s.group.starts_with('0'));
    assert!(!measure(&small).unwrap().trusted(&settings()));
    // 답안 수는 넉넉해도 묶음이 적으면 서로 다른 내용이 적은 것이다.
    let mut few = perfect();
    few.retain(|s| s.group != "1-0");
    let few = measure(&few).unwrap();
    assert!(few.answers >= MIN_ANSWERS && !few.trusted(&settings()));
}
