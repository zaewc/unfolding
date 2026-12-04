//! #55 server-side, version-bound per-question grading. This module neither
//! grants assessment passes/Verified nor records attempts, progress or rewards.
//! Answer keys have no serialization implementation and Debug never prints them.

use std::collections::BTreeSet;
use std::fmt;

const MAX_ITEMS: usize = 64;
const MAX_TEXT: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionVersion {
    pub lesson_version: String,
    pub assessment_version: String,
    pub question_id: String,
}

#[derive(Clone)]
enum Key {
    Choice {
        options: Vec<String>,
        correct: BTreeSet<String>,
    },
    Blanks(Vec<Vec<String>>),
    Order(Vec<String>),
}

#[derive(Clone)]
pub struct Question {
    version: QuestionVersion,
    key: Key,
}

/// Submitted values, never a caller-provided score or correctness flag.
pub enum Answer {
    Choice(Vec<String>),
    Blanks(Vec<String>),
    Order(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Correctness {
    Correct,
    Incorrect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradeError {
    InvalidQuestion,
    VersionMismatch,
    InvalidAnswer,
    AnswerRevealed,
}

fn id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}

fn distinct_ids(values: &[String], min: usize) -> bool {
    (min..=MAX_ITEMS).contains(&values.len())
        && values.iter().all(|v| id(v))
        && values.iter().collect::<BTreeSet<_>>().len() == values.len()
}

impl Question {
    fn new(version: QuestionVersion, key: Key) -> Result<Self, GradeError> {
        if ![
            &version.lesson_version,
            &version.assessment_version,
            &version.question_id,
        ]
        .into_iter()
        .all(|v| id(v))
        {
            return Err(GradeError::InvalidQuestion);
        }
        Ok(Self { version, key })
    }

    /// One or more correct option IDs. Selection order is immaterial.
    pub fn multiple_choice(
        version: QuestionVersion,
        options: Vec<String>,
        correct: Vec<String>,
    ) -> Result<Self, GradeError> {
        if !distinct_ids(&options, 2)
            || !distinct_ids(&correct, 1)
            || correct.iter().any(|v| !options.contains(v))
        {
            return Err(GradeError::InvalidQuestion);
        }
        Self::new(
            version,
            Key::Choice {
                options,
                correct: correct.into_iter().collect(),
            },
        )
    }

    /// Accepted alternatives for each positional blank. Match exact text: no
    /// implicit case, whitespace, or Unicode normalization of code answers.
    pub fn blanks(
        version: QuestionVersion,
        accepted: Vec<Vec<String>>,
    ) -> Result<Self, GradeError> {
        if !(1..=MAX_ITEMS).contains(&accepted.len())
            || accepted.iter().any(|variants| {
                !(1..=MAX_ITEMS).contains(&variants.len())
                    || variants.iter().any(|s| s.is_empty() || s.len() > MAX_TEXT)
                    || variants.iter().collect::<BTreeSet<_>>().len() != variants.len()
            })
        {
            return Err(GradeError::InvalidQuestion);
        }
        Self::new(version, Key::Blanks(accepted))
    }

    /// Canonical order of opaque step IDs, not user-submitted source code.
    pub fn ordering(version: QuestionVersion, ordered: Vec<String>) -> Result<Self, GradeError> {
        if !distinct_ids(&ordered, 2) {
            return Err(GradeError::InvalidQuestion);
        }
        Self::new(version, Key::Order(ordered))
    }

    /// `answer_revealed` is trusted server attempt state; never accept it from
    /// the submitted answer. Duplicate-attempt accounting belongs to the store.
    pub fn grade(
        &self,
        version: &QuestionVersion,
        answer: &Answer,
        answer_revealed: bool,
    ) -> Result<Correctness, GradeError> {
        if version != &self.version {
            return Err(GradeError::VersionMismatch);
        }
        if answer_revealed {
            return Err(GradeError::AnswerRevealed);
        }
        let correct = match (&self.key, answer) {
            (Key::Choice { options, correct }, Answer::Choice(selected)) => {
                if !distinct_ids(selected, 1) || selected.iter().any(|v| !options.contains(v)) {
                    return Err(GradeError::InvalidAnswer);
                }
                selected.iter().cloned().collect::<BTreeSet<_>>() == *correct
            }
            (Key::Blanks(accepted), Answer::Blanks(values)) => {
                if values.len() != accepted.len() || values.iter().any(|s| s.len() > MAX_TEXT) {
                    return Err(GradeError::InvalidAnswer);
                }
                accepted
                    .iter()
                    .zip(values)
                    .all(|(variants, value)| variants.contains(value))
            }
            (Key::Order(ordered), Answer::Order(values)) => {
                if !distinct_ids(values, ordered.len())
                    || values.len() != ordered.len()
                    || values.iter().any(|v| !ordered.contains(v))
                {
                    return Err(GradeError::InvalidAnswer);
                }
                values == ordered
            }
            _ => return Err(GradeError::InvalidAnswer),
        };
        Ok(if correct {
            Correctness::Correct
        } else {
            Correctness::Incorrect
        })
    }
}

impl fmt::Debug for Question {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Question(<server-side answer key>)")
    }
}

impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::Choice(_) => "Choice",
            Self::Blanks(_) => "Blanks",
            Self::Order(_) => "Order",
        };
        write!(f, "Answer::{kind}(<redacted>)")
    }
}
