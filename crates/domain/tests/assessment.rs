use unfolding_domain::learning::assessment::{
    Answer, Correctness::*, GradeError::*, Question, QuestionVersion,
};

fn ids(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| (*v).into()).collect()
}
fn version() -> QuestionVersion {
    QuestionVersion {
        lesson_version: "lesson-v1".into(),
        assessment_version: "assessment-v1".into(),
        question_id: "q-1".into(),
    }
}

#[test]
fn choices_are_exact_sets_not_partial_credit_or_click_counts() {
    let q = Question::multiple_choice(version(), ids(&["a", "b", "c"]), ids(&["a", "c"])).unwrap();
    for _ in 0..3 {
        assert_eq!(
            q.grade(&version(), &Answer::Choice(ids(&["c", "a"])), false),
            Ok(Correct)
        );
    }
    for selected in [&["a"][..], &["a", "b", "c"], &["b"]] {
        assert_eq!(
            q.grade(&version(), &Answer::Choice(ids(selected)), false),
            Ok(Incorrect)
        );
    }
    for selected in [&[][..], &["a", "a"], &["foreign"]] {
        assert_eq!(
            q.grade(&version(), &Answer::Choice(ids(selected)), false),
            Err(InvalidAnswer)
        );
    }
}

#[test]
fn blanks_accept_explicit_alternatives_and_preserve_code_semantics() {
    let q = Question::blanks(version(), vec![ids(&["let", "const"]), ids(&["한국어"])]).unwrap();
    for first in ["let", "const"] {
        assert_eq!(
            q.grade(&version(), &Answer::Blanks(ids(&[first, "한국어"])), false),
            Ok(Correct)
        );
    }
    for first in ["LET", " let", "let ", ""] {
        assert_eq!(
            q.grade(&version(), &Answer::Blanks(ids(&[first, "한국어"])), false),
            Ok(Incorrect)
        );
    }
    assert_eq!(
        q.grade(&version(), &Answer::Blanks(ids(&["let"])), false),
        Err(InvalidAnswer)
    );
    assert_eq!(
        q.grade(&version(), &Answer::Choice(ids(&["let"])), false),
        Err(InvalidAnswer)
    );
}

#[test]
fn order_answers_are_full_permutations_of_stable_step_ids() {
    let q = Question::ordering(version(), ids(&["validate", "write", "respond"])).unwrap();
    assert_eq!(
        q.grade(
            &version(),
            &Answer::Order(ids(&["validate", "write", "respond"])),
            false
        ),
        Ok(Correct)
    );
    assert_eq!(
        q.grade(
            &version(),
            &Answer::Order(ids(&["write", "validate", "respond"])),
            false
        ),
        Ok(Incorrect)
    );
    for values in [
        &["validate", "write"][..],
        &["validate", "write", "write"],
        &["validate", "write", "foreign"],
    ] {
        assert_eq!(
            q.grade(&version(), &Answer::Order(ids(values)), false),
            Err(InvalidAnswer)
        );
    }
}

#[test]
fn mismatched_versions_and_revealed_answers_cannot_be_graded() {
    let q = Question::ordering(version(), ids(&["a", "b"])).unwrap();
    let answer = Answer::Order(ids(&["a", "b"]));
    for field in 0..3 {
        let mut changed = version();
        match field {
            0 => changed.lesson_version = "lesson-v2".into(),
            1 => changed.assessment_version = "assessment-v2".into(),
            _ => changed.question_id = "q-2".into(),
        }
        assert_eq!(q.grade(&changed, &answer, false), Err(VersionMismatch));
    }
    assert_eq!(q.grade(&version(), &answer, true), Err(AnswerRevealed));
    assert_eq!(q.grade(&version(), &answer, false), Ok(Correct));
}

#[test]
fn invalid_keys_and_unbounded_inputs_are_refused_without_echoing_content() {
    for (options, correct) in [
        (ids(&["a"]), ids(&["a"])),
        (ids(&["a", "a"]), ids(&["a"])),
        (ids(&["a", "b"]), ids(&["foreign"])),
    ] {
        assert!(matches!(
            Question::multiple_choice(version(), options, correct),
            Err(InvalidQuestion)
        ));
    }
    assert!(matches!(
        Question::ordering(version(), ids(&["a", "a"])),
        Err(InvalidQuestion)
    ));
    assert!(matches!(
        Question::blanks(version(), vec![vec![]]),
        Err(InvalidQuestion)
    ));
    assert!(matches!(
        Question::blanks(version(), vec![ids(&["", "x"])]),
        Err(InvalidQuestion)
    ));
    let q = Question::blanks(version(), vec![ids(&["sentinel-private-answer"])]).unwrap();
    let answer = Answer::Blanks(ids(&["sentinel-private-submission"]));
    assert!(!format!("{q:?} {answer:?}").contains("sentinel"));
    assert_eq!(
        q.grade(&version(), &Answer::Blanks(vec!["x".repeat(4097)]), false),
        Err(InvalidAnswer)
    );
    let mut invalid = version();
    invalid.question_id = "private text".into();
    assert!(matches!(
        Question::ordering(invalid, ids(&["a", "b"])),
        Err(InvalidQuestion)
    ));
}
