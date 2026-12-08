//! #55 문항 유형과 결정적 채점. 객관식·빈칸·코드 순서는 AI 호출 없이 서버에서 채점한다.
//!
//! 정답을 담은 타입은 직렬화하지 않는다. 클라이언트에는 [`Question::view`]만 보낸다
//! (domain-model.md 불변 조건 6). 부분 점수는 없다. 형식이 맞지 않거나 덜 채운 답안은
//! 오답이 아니라 [`AnswerError`]라서 숙련도 관찰로 남기지 않는다.
//! 다른 버전에 낸 답안과 정답을 이미 본 시도는 채점하지 않는다. 레슨 통과 기준은 여기서 정하지 않는다.

use std::collections::BTreeSet;
use std::fmt;

use serde::Serialize;

/// 선택지 하나 또는 코드 한 줄.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub id: String,
    pub text: String,
}

/// 문항 유형과 정답. 서버만 가진다.
#[derive(Clone, PartialEq, Eq)]
pub enum QuestionKind {
    /// `correct`와 정확히 같은 집합을 골라야 정답이다. 정답이 하나면 하나만 고를 수 있다.
    MultipleChoice {
        options: Vec<Choice>,
        correct: BTreeSet<String>,
    },
    /// 빈칸마다 허용 답안 목록. 앞뒤 공백만 무시하고 대소문자는 구분한다.
    // shortcut: 유니코드 정규화를 하지 않는다. 한글 답안을 받는 문항이 생기면 NFC로 맞춘다.
    FillBlank { blanks: Vec<Vec<String>> },
    /// `lines`는 보여줄 순서, `order`는 정답 순서의 줄 ID다.
    CodeOrder {
        lines: Vec<Choice>,
        order: Vec<String>,
    },
}

/// 문항이 속한 레슨·Assessment 버전.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssessmentVersion {
    pub lesson: String,
    pub assessment: String,
}

/// 검증을 통과한 문항.
#[derive(Clone, PartialEq, Eq)]
pub struct Question {
    id: String,
    version: AssessmentVersion,
    prompt: String,
    kind: QuestionKind,
}

/// 정답이 로그에 남지 않게 ID만 출력한다.
impl fmt::Debug for Question {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Question({})", self.id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionError {
    /// ID·버전·지문·선택지·코드 줄이 비었다.
    Empty,
    /// 선택지나 줄이 두 개 미만이거나 빈칸이 없다.
    TooFew,
    DuplicateId,
    /// 객관식 선택지의 내용이 같아 구분할 수 없다.
    DuplicateText,
    /// 정답이 없거나, 객관식 선택지가 모두 정답이거나, 선택지·줄과 맞지 않는다.
    BadKey,
    /// 보여주는 줄 순서가 이미 정답이다.
    OrderRevealsAnswer,
}

/// 제출한 답안.
#[derive(Clone, PartialEq, Eq)]
pub enum Answer {
    MultipleChoice { selected: Vec<String> },
    FillBlank { blanks: Vec<String> },
    CodeOrder { order: Vec<String> },
}

/// 제출한 코드가 로그에 남지 않게 유형과 개수만 출력한다.
impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, count) = match self {
            Self::MultipleChoice { selected } => ("MultipleChoice", selected.len()),
            Self::FillBlank { blanks } => ("FillBlank", blanks.len()),
            Self::CodeOrder { order } => ("CodeOrder", order.len()),
        };
        write!(f, "Answer::{kind}({count})")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerError {
    /// 채점할 문항과 다른 레슨·Assessment 버전에 낸 답안.
    VersionMismatch,
    /// 정답을 이미 본 시도.
    AnswerRevealed,
    /// 문항과 다른 유형의 답안.
    KindMismatch,
    /// 고르지 않았거나 덜 채웠다.
    Incomplete,
    /// 없는 ID, 중복 선택, 단일 선택 문항의 복수 선택, 개수·길이 초과.
    Invalid,
}

/// 제출 전에 클라이언트에 보내는 문항. 정답이 없다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuestionView<'a> {
    pub id: &'a str,
    pub prompt: &'a str,
    #[serde(flatten)]
    pub body: BodyView<'a>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BodyView<'a> {
    /// `multiple`은 정답이 둘 이상인지다. 정답 개수는 보내지 않는다.
    MultipleChoice {
        options: &'a [Choice],
        multiple: bool,
    },
    FillBlank {
        blanks: usize,
    },
    CodeOrder {
        lines: &'a [Choice],
    },
}

fn is_empty_text(text: &str) -> bool {
    text.trim().is_empty()
}

/// 중복이 없다.
fn distinct<T: Ord>(items: impl ExactSizeIterator<Item = T>) -> bool {
    let len = items.len();
    items.collect::<BTreeSet<T>>().len() == len
}

fn has_id(choices: &[Choice], id: &str) -> bool {
    choices.iter().any(|c| c.id == id)
}

fn check_choices(choices: &[Choice]) -> Result<(), QuestionError> {
    if choices.len() < 2 {
        return Err(QuestionError::TooFew);
    }
    if choices
        .iter()
        .any(|c| is_empty_text(&c.id) || is_empty_text(&c.text))
    {
        return Err(QuestionError::Empty);
    }
    if !distinct(choices.iter().map(|c| &c.id)) {
        return Err(QuestionError::DuplicateId);
    }
    Ok(())
}

/// `order`의 줄 내용. `lines`의 ID를 한 번씩 모두 쓰지 않으면 `None`이다.
fn ordered_texts<'a>(lines: &'a [Choice], order: &[String]) -> Option<Vec<&'a str>> {
    if order.len() != lines.len() || !distinct(order.iter()) {
        return None;
    }
    order
        .iter()
        .map(|id| lines.iter().find(|l| l.id == *id).map(|l| l.text.as_str()))
        .collect()
}

/// 내용이 같은 줄(`}` 등)은 서로 바뀌어도 같은 코드라 ID가 아니라 내용을 비교한다.
fn same_code(lines: &[Choice], shown: &[&str]) -> bool {
    lines
        .iter()
        .map(|l| l.text.as_str())
        .eq(shown.iter().copied())
}

fn check_kind(kind: &QuestionKind) -> Result<(), QuestionError> {
    match kind {
        QuestionKind::MultipleChoice { options, correct } => {
            check_choices(options)?;
            if !distinct(options.iter().map(|o| o.text.trim())) {
                return Err(QuestionError::DuplicateText);
            }
            // 모든 선택지가 정답이면 전부 고르기만으로 맞힌다.
            let all = correct.len() == options.len();
            if correct.is_empty() || all || !correct.iter().all(|id| has_id(options, id)) {
                return Err(QuestionError::BadKey);
            }
        }
        QuestionKind::FillBlank { blanks } => {
            if blanks.is_empty() {
                return Err(QuestionError::TooFew);
            }
            let unusable = |a: &Vec<String>| a.is_empty() || a.iter().any(|a| is_empty_text(a));
            if blanks.iter().any(unusable) {
                return Err(QuestionError::BadKey);
            }
        }
        QuestionKind::CodeOrder { lines, order } => {
            check_choices(lines)?;
            let answer = ordered_texts(lines, order).ok_or(QuestionError::BadKey)?;
            if same_code(lines, &answer) {
                return Err(QuestionError::OrderRevealsAnswer);
            }
        }
    }
    Ok(())
}

impl Question {
    pub fn new(
        id: &str,
        version: AssessmentVersion,
        prompt: &str,
        kind: QuestionKind,
    ) -> Result<Self, QuestionError> {
        let texts = [id, &version.lesson, &version.assessment, prompt];
        if texts.into_iter().any(is_empty_text) {
            return Err(QuestionError::Empty);
        }
        check_kind(&kind)?;
        Ok(Self {
            id: id.into(),
            version,
            prompt: prompt.into(),
            kind,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn view(&self) -> QuestionView<'_> {
        let body = match &self.kind {
            QuestionKind::MultipleChoice { options, correct } => BodyView::MultipleChoice {
                options,
                multiple: correct.len() > 1,
            },
            QuestionKind::FillBlank { blanks } => BodyView::FillBlank {
                blanks: blanks.len(),
            },
            QuestionKind::CodeOrder { lines, .. } => BodyView::CodeOrder { lines },
        };
        QuestionView {
            id: &self.id,
            prompt: &self.prompt,
            body,
        }
    }

    /// 정답 여부. 같은 입력은 언제나 같은 결과다. `version`은 답안을 낸 버전이다.
    /// `answer_revealed`는 서버가 가진 시도 상태이며 클라이언트 값을 받지 않는다.
    pub fn grade(
        &self,
        version: &AssessmentVersion,
        answer: &Answer,
        answer_revealed: bool,
    ) -> Result<bool, AnswerError> {
        if *version != self.version {
            return Err(AnswerError::VersionMismatch);
        }
        if answer_revealed {
            return Err(AnswerError::AnswerRevealed);
        }
        match (&self.kind, answer) {
            (
                QuestionKind::MultipleChoice { options, correct },
                Answer::MultipleChoice { selected },
            ) => {
                if selected.is_empty() {
                    return Err(AnswerError::Incomplete);
                }
                let too_many = correct.len() == 1 && selected.len() > 1;
                let unknown = !selected.iter().all(|id| has_id(options, id));
                if too_many || unknown || !distinct(selected.iter()) {
                    return Err(AnswerError::Invalid);
                }
                Ok(selected.iter().collect::<BTreeSet<_>>() == correct.iter().collect())
            }
            (QuestionKind::FillBlank { blanks }, Answer::FillBlank { blanks: filled }) => {
                if filled.len() > blanks.len() {
                    return Err(AnswerError::Invalid);
                }
                if filled.len() < blanks.len() || filled.iter().any(|f| is_empty_text(f)) {
                    return Err(AnswerError::Incomplete);
                }
                Ok(blanks
                    .iter()
                    .zip(filled)
                    .all(|(accepted, f)| accepted.iter().any(|a| a.trim() == f.trim())))
            }
            (QuestionKind::CodeOrder { lines, order }, Answer::CodeOrder { order: submitted }) => {
                if submitted.len() < lines.len() {
                    return Err(AnswerError::Incomplete);
                }
                let submitted = ordered_texts(lines, submitted).ok_or(AnswerError::Invalid)?;
                Ok(ordered_texts(lines, order) == Some(submitted))
            }
            _ => Err(AnswerError::KindMismatch),
        }
    }
}
