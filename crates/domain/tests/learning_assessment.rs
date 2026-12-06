//! #55 문항 유형과 결정적 채점.

use unfolding_domain::learning::assessment::*;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).into()).collect()
}

fn choices(items: &[(&str, &str)]) -> Vec<Choice> {
    items
        .iter()
        .map(|(id, text)| Choice {
            id: (*id).into(),
            text: (*text).into(),
        })
        .collect()
}

fn multiple(correct: &[&str]) -> QuestionKind {
    QuestionKind::MultipleChoice {
        options: choices(&[("a", "commit"), ("b", "rollback"), ("c", "ignore")]),
        correct: strings(correct).into_iter().collect(),
    }
}

fn fill(blanks: &[&[&str]]) -> QuestionKind {
    QuestionKind::FillBlank {
        blanks: blanks.iter().map(|b| strings(b)).collect(),
    }
}

/// 정답 코드: `if a {`, `x();`, `}`, `y();`, `}`.
fn code_order(order: &[&str]) -> QuestionKind {
    QuestionKind::CodeOrder {
        lines: choices(&[
            ("p", "y();"),
            ("q", "}"),
            ("r", "if a {"),
            ("s", "}"),
            ("t", "x();"),
        ]),
        order: strings(order),
    }
}

const ORDER: [&str; 5] = ["r", "t", "q", "p", "s"];

fn version() -> AssessmentVersion {
    AssessmentVersion {
        lesson: "lesson-v1".into(),
        assessment: "assessment-v1".into(),
    }
}

fn grade(q: &Question, answer: &Answer) -> Result<bool, AnswerError> {
    q.grade(&version(), answer, false)
}

fn question(kind: QuestionKind) -> Question {
    Question::new("q1", version(), "지문", kind).unwrap()
}

fn selected(ids: &[&str]) -> Answer {
    Answer::MultipleChoice {
        selected: strings(ids),
    }
}

fn filled(blanks: &[&str]) -> Answer {
    Answer::FillBlank {
        blanks: strings(blanks),
    }
}

fn ordered(ids: &[&str]) -> Answer {
    Answer::CodeOrder {
        order: strings(ids),
    }
}

#[test]
fn multiple_choice_needs_exactly_the_correct_set() {
    let q = question(multiple(&["a", "b"]));
    assert_eq!(grade(&q, &selected(&["b", "a"])), Ok(true));
    assert_eq!(grade(&q, &selected(&["a"])), Ok(false));
    assert_eq!(grade(&q, &selected(&["a", "b", "c"])), Ok(false));
}

#[test]
fn multiple_choice_rejects_unusable_answers() {
    let q = question(multiple(&["a"]));
    assert_eq!(grade(&q, &selected(&[])), Err(AnswerError::Incomplete));
    assert_eq!(grade(&q, &selected(&["z"])), Err(AnswerError::Invalid));
    assert_eq!(grade(&q, &selected(&["a", "a"])), Err(AnswerError::Invalid));
    // 정답이 하나인 문항에서 여럿을 고르면 찍기라 받지 않는다.
    assert_eq!(grade(&q, &selected(&["a", "b"])), Err(AnswerError::Invalid));
    assert_eq!(grade(&q, &filled(&["a"])), Err(AnswerError::KindMismatch));
}

#[test]
fn blanks_ignore_outer_space_but_not_case() {
    let q = question(fill(&[&["await"], &["Ok", "Ok(())"]]));
    assert_eq!(grade(&q, &filled(&[" await\n", "Ok(())"])), Ok(true));
    assert_eq!(grade(&q, &filled(&["Await", "Ok"])), Ok(false));
    assert_eq!(grade(&q, &filled(&["Ok", "await"])), Ok(false));
}

#[test]
fn blanks_must_all_be_filled() {
    let q = question(fill(&[&["a"], &["b"]]));
    assert_eq!(grade(&q, &filled(&["a"])), Err(AnswerError::Incomplete));
    assert_eq!(
        grade(&q, &filled(&["a", "  "])),
        Err(AnswerError::Incomplete)
    );
    assert_eq!(
        grade(&q, &filled(&["a", "b", "c"])),
        Err(AnswerError::Invalid)
    );
}

#[test]
fn code_order_accepts_swapped_identical_lines() {
    let q = question(code_order(&ORDER));
    assert_eq!(grade(&q, &ordered(&ORDER)), Ok(true));
    assert_eq!(grade(&q, &ordered(&["r", "t", "s", "p", "q"])), Ok(true));
    assert_eq!(grade(&q, &ordered(&["r", "p", "q", "t", "s"])), Ok(false));
}

#[test]
fn code_order_needs_every_line_once() {
    let q = question(code_order(&ORDER));
    assert_eq!(
        grade(&q, &ordered(&["r", "t"])),
        Err(AnswerError::Incomplete)
    );
    assert_eq!(
        grade(&q, &ordered(&["r", "t", "q", "p", "q"])),
        Err(AnswerError::Invalid)
    );
    assert_eq!(
        grade(&q, &ordered(&["r", "t", "q", "p", "z"])),
        Err(AnswerError::Invalid)
    );
}

#[test]
fn unusable_questions_are_rejected() {
    let new = |kind| Question::new("q1", version(), "지문", kind).map(|_| ());
    assert_eq!(new(multiple(&[])), Err(QuestionError::BadKey));
    assert_eq!(new(multiple(&["z"])), Err(QuestionError::BadKey));
    assert_eq!(new(multiple(&["a", "b", "c"])), Err(QuestionError::BadKey));
    let same_text = QuestionKind::MultipleChoice {
        options: choices(&[("a", "x"), ("b", " x ")]),
        correct: ["a".to_string()].into(),
    };
    assert_eq!(new(same_text), Err(QuestionError::DuplicateText));
    assert_eq!(new(fill(&[])), Err(QuestionError::TooFew));
    assert_eq!(new(fill(&[&[]])), Err(QuestionError::BadKey));
    assert_eq!(new(fill(&[&[" "]])), Err(QuestionError::BadKey));
    assert_eq!(new(code_order(&["r", "t"])), Err(QuestionError::BadKey));
    let duplicated = QuestionKind::MultipleChoice {
        options: choices(&[("a", "x"), ("a", "y")]),
        correct: ["a".to_string()].into(),
    };
    assert_eq!(new(duplicated), Err(QuestionError::DuplicateId));
    assert_eq!(
        Question::new("q1", version(), " ", multiple(&["a"])).map(|_| ()),
        Err(QuestionError::Empty)
    );
}

#[test]
fn code_order_must_not_be_shown_already_solved() {
    // 보여주는 순서는 p q r s t. 내용이 같은 q·s를 바꿔도 화면의 코드는 정답 그대로다.
    let shown = code_order(&["p", "s", "r", "q", "t"]);
    assert_eq!(
        Question::new("q1", version(), "지문", shown).map(|_| ()),
        Err(QuestionError::OrderRevealsAnswer)
    );
}

#[test]
fn other_versions_and_revealed_answers_are_not_graded() {
    let q = question(multiple(&["a"]));
    let answer = selected(&["a"]);
    let mut lesson = version();
    lesson.lesson = "lesson-v2".into();
    let mut assessment = version();
    assessment.assessment = "assessment-v2".into();
    for other in [lesson, assessment] {
        assert_eq!(
            q.grade(&other, &answer, false),
            Err(AnswerError::VersionMismatch)
        );
    }
    assert_eq!(
        q.grade(&version(), &answer, true),
        Err(AnswerError::AnswerRevealed)
    );
    let mut empty = version();
    empty.assessment = " ".into();
    assert_eq!(
        Question::new("q1", empty, "지문", multiple(&["a"])).map(|_| ()),
        Err(QuestionError::Empty)
    );
}

#[test]
fn debug_output_of_answers_carries_no_submitted_content() {
    for answer in [
        selected(&["secret-id"]),
        filled(&["secret-code"]),
        ordered(&["secret-line"]),
    ] {
        assert!(!format!("{answer:?}").contains("secret"));
    }
    assert_eq!(format!("{:?}", filled(&["a", "b"])), "Answer::FillBlank(2)");
}

#[test]
fn the_client_view_and_debug_output_carry_no_answer() {
    let q = question(fill(&[&["secret-answer"]]));
    assert_eq!(
        serde_json::to_value(q.view()).unwrap(),
        serde_json::json!({ "id": "q1", "prompt": "지문", "type": "fill_blank", "blanks": 1 })
    );
    assert!(!format!("{q:?}").contains("secret-answer"));

    let multiple_flag =
        |kind| serde_json::to_value(question(kind).view()).unwrap()["multiple"].clone();
    assert_eq!(multiple_flag(multiple(&["b"])), serde_json::json!(false));
    assert_eq!(
        multiple_flag(multiple(&["a", "b"])),
        serde_json::json!(true)
    );

    for kind in [multiple(&["b"]), code_order(&ORDER)] {
        let view = serde_json::to_value(question(kind).view()).unwrap();
        assert!(view.get("correct").is_none() && view.get("order").is_none());
    }
}
