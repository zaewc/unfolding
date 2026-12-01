//! Minimal-text builder (#270): keeps career, project and skill sections and drops
//! the leading personal-details block and unrelated sections. Heading detection is
//! a heuristic over a fixed list of short heading lines (Korean and English).

use std::fmt;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    /// No career/project/skill heading found; the full text is returned.
    Low,
    /// Only a skills heading found.
    Medium,
    /// At least one career or project heading found.
    High,
}

/// A kept section: heading line through the end of its body, in original char offsets.
#[derive(Clone, PartialEq, Eq)]
pub struct Section {
    pub heading: String,
    pub original_range: Range<usize>,
}

impl fmt::Debug for Section {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Section {{ original: {:?} }}", self.original_range)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Minimal {
    pub sections: Vec<Section>,
    pub text: String,
    pub confidence: Confidence,
}

impl fmt::Debug for Minimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Minimal {{ sections: {}, chars: {}, confidence: {:?} }}",
            self.sections.len(),
            self.text.chars().count(),
            self.confidence
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Primary,
    Skills,
    Other,
}

const PRIMARY: [&str; 26] = [
    "경력",
    "경력사항",
    "주요경력",
    "경력기술서",
    "업무경력",
    "업무경험",
    "경험",
    "주요경험",
    "프로젝트",
    "프로젝트경험",
    "주요프로젝트",
    "프로젝트경력",
    "업무",
    "주요업무",
    "experience",
    "workexperience",
    "professionalexperience",
    "work",
    "workhistory",
    "employment",
    "employmenthistory",
    "projects",
    "project",
    "selectedprojects",
    "projectexperience",
    "relevantexperience",
];
const SKILLS: [&str; 10] = [
    "기술",
    "기술스택",
    "보유기술",
    "스킬",
    "주요기술",
    "skills",
    "technicalskills",
    "techstack",
    "technologies",
    "keyskills",
];
const OTHER: [&str; 24] = [
    "인적사항",
    "개인정보",
    "기본정보",
    "연락처",
    "학력",
    "학력사항",
    "자기소개",
    "자기소개서",
    "지원동기",
    "수상",
    "수상경력",
    "자격증",
    "어학",
    "교육",
    "personalinformation",
    "personaldetails",
    "contact",
    "education",
    "summary",
    "profile",
    "objective",
    "awards",
    "certifications",
    "references",
];

fn classify(line: &[char]) -> Option<Class> {
    let s: Vec<char> = line
        .iter()
        .copied()
        .skip_while(|c| c.is_whitespace() || "#*[【■□●○▶◆".contains(*c))
        .collect();
    let compact: String = s
        .iter()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect();
    let bulleted = s.first().is_some_and(|c| "-•·".contains(*c));
    if bulleted || compact.is_empty() || s.len() > 40 {
        return None;
    }
    if PRIMARY.contains(&compact.as_str()) {
        Some(Class::Primary)
    } else if SKILLS.contains(&compact.as_str()) {
        Some(Class::Skills)
    } else if OTHER.contains(&compact.as_str()) {
        Some(Class::Other)
    } else {
        None
    }
}

pub fn minimal_text(text: &str) -> Minimal {
    let chars: Vec<char> = text.chars().collect();
    let mut lines = Vec::new();
    let mut s = 0;
    for (i, &c) in chars.iter().enumerate() {
        if c == '\n' {
            lines.push(s..i);
            s = i + 1;
        }
    }
    lines.push(s..chars.len());

    let mut sections: Vec<Section> = Vec::new();
    let (mut open, mut seen_primary, mut seen_skills) =
        (None::<(usize, usize, usize)>, false, false);
    let close = |open: &mut Option<(usize, usize, usize)>, sections: &mut Vec<Section>| {
        if let Some((hs, he, last)) = open.take() {
            sections.push(Section {
                heading: chars[hs..he].iter().collect::<String>().trim().to_string(),
                original_range: hs..last,
            });
        }
    };
    for l in &lines {
        match classify(&chars[l.clone()]) {
            Some(class) => {
                close(&mut open, &mut sections);
                if class != Class::Other {
                    seen_primary |= class == Class::Primary;
                    seen_skills |= class == Class::Skills;
                    open = Some((l.start, l.end, l.end));
                }
            }
            None => {
                if let Some(o) = open.as_mut()
                    && chars[l.clone()].iter().any(|c| !c.is_whitespace())
                {
                    o.2 = l.end;
                }
            }
        }
    }
    close(&mut open, &mut sections);

    if sections.is_empty() {
        return Minimal {
            sections,
            text: text.to_string(),
            confidence: Confidence::Low,
        };
    }
    let body: Vec<String> = sections
        .iter()
        .map(|s| chars[s.original_range.clone()].iter().collect())
        .collect();
    let confidence = if seen_primary {
        Confidence::High
    } else if seen_skills {
        Confidence::Medium
    } else {
        Confidence::Low
    };
    Minimal {
        text: body.join("\n\n"),
        sections,
        confidence,
    }
}
