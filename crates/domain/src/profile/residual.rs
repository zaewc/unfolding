//! Residual-risk warnings (#270): name-like tokens next to titles or honorifics.
//! They are reported, never replaced, and carry only a kind and a char range.
//! Heuristics are deliberately noisy; they flag for the user preview.

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarningKind {
    HangulNameNearTitle,
    LatinNameNearTitle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub kind: WarningKind,
    /// Char offsets in the original text.
    pub range: Range<usize>,
}

/// Longest first so a suffix like `선생님` wins over `님`.
const KO_TITLES: [&str; 22] = [
    "본부장",
    "센터장",
    "매니저",
    "선생님",
    "팀장",
    "대표",
    "교수",
    "이사",
    "부장",
    "과장",
    "차장",
    "대리",
    "사원",
    "실장",
    "박사",
    "사장",
    "리더",
    "책임",
    "선임",
    "수석",
    "님",
    "씨",
];
const LATIN_HONORIFICS: [&str; 7] = ["mr", "mrs", "ms", "miss", "dr", "prof", "professor"];
const LATIN_ROLES: [&str; 11] = [
    "manager",
    "director",
    "ceo",
    "cto",
    "cfo",
    "coo",
    "recruiter",
    "supervisor",
    "mentor",
    "founder",
    "head",
];

pub fn scan(orig: &[char], claimed: &[bool]) -> Vec<Warning> {
    let mut out = hangul(orig);
    out.extend(latin(orig));
    out.retain(|w| !claimed[w.range.clone()].iter().any(|&c| c));
    out.sort_by_key(|w| (w.range.start, w.range.end));
    out.dedup_by(|a, b| a.range == b.range);
    out
}

fn tokens(orig: &[char], is_tok: impl Fn(char) -> bool) -> Vec<Range<usize>> {
    let (mut out, mut i) = (Vec::new(), 0);
    while i < orig.len() {
        if is_tok(orig[i]) {
            let s = i;
            while i < orig.len() && is_tok(orig[i]) {
                i += 1;
            }
            out.push(s..i);
        } else {
            i += 1;
        }
    }
    out
}

fn is_title(s: &[char]) -> bool {
    KO_TITLES.iter().any(|t| t.chars().eq(s.iter().copied()))
}

fn starts_with_title(s: &[char]) -> bool {
    KO_TITLES.iter().any(|t| {
        let t: Vec<char> = t.chars().collect();
        s.starts_with(&t)
    })
}

fn hangul(orig: &[char]) -> Vec<Warning> {
    let toks = tokens(orig, |c| ('\u{AC00}'..='\u{D7A3}').contains(&c));
    let mut out = Vec::new();
    let mut warn = |r: Range<usize>| {
        out.push(Warning {
            kind: WarningKind::HangulNameNearTitle,
            range: r,
        });
    };
    for (k, t) in toks.iter().enumerate() {
        let text = &orig[t.clone()];
        // Attached: 김철수님, 박지민씨, 이영희팀장 (at most a 2-char particle after).
        for p in 2..=4.min(text.len()) {
            let rest = &text[p..];
            let hit = KO_TITLES.iter().any(|ti| {
                let ti: Vec<char> = ti.chars().collect();
                rest.starts_with(&ti) && rest.len() - ti.len() <= 2
            });
            if hit && !is_title(&text[..p]) && !starts_with_title(&text[..p]) {
                warn(t.start..t.start + p);
                break;
            }
        }
        let Some(next) = toks
            .get(k + 1)
            .filter(|n| n.start == t.end + 1 && orig[t.end] == ' ')
        else {
            continue;
        };
        let next_text = &orig[next.clone()];
        // Separated: 홍길동 팀장 / title first: 대표 홍길동.
        if (2..=4).contains(&text.len()) && !starts_with_title(text) && starts_with_title(next_text)
        {
            warn(t.clone());
        }
        if is_title(text)
            && !matches!(text, ['님'] | ['씨'])
            && next_text.len() == 3
            && !starts_with_title(next_text)
        {
            warn(next.clone());
        }
    }
    out
}

fn cap_word(w: &[char]) -> bool {
    w.len() >= 2 && w[0].is_ascii_uppercase() && w[1..].iter().all(|c| c.is_ascii_lowercase())
}

fn latin(orig: &[char]) -> Vec<Warning> {
    let toks = tokens(orig, |c| c.is_ascii_alphabetic());
    let word = |k: usize| -> String {
        orig[toks[k].clone()]
            .iter()
            .collect::<String>()
            .to_lowercase()
    };
    let caps = |k: usize| k < toks.len() && cap_word(&orig[toks[k].clone()]);
    // Gap between token k and k+1 as a string.
    let gap = |k: usize| -> String {
        toks.get(k + 1).map_or(String::new(), |n| {
            orig[toks[k].end..n.start].iter().collect()
        })
    };
    let mut out = Vec::new();
    let mut warn = |a: usize, b: usize| {
        out.push(Warning {
            kind: WarningKind::LatinNameNearTitle,
            range: toks[a].start..toks[b].end,
        });
    };
    for k in 0..toks.len() {
        let w = word(k);
        // Dr. John Smith / Ms Park
        if LATIN_HONORIFICS.contains(&w.as_str())
            && matches!(gap(k).as_str(), " " | ". ")
            && caps(k + 1)
        {
            let two = gap(k + 1) == " " && caps(k + 2);
            warn(k + 1, k + 1 + usize::from(two));
        }
        if LATIN_ROLES.contains(&w.as_str()) {
            // Manager: Jane Doe / CEO John Smith
            if matches!(gap(k).as_str(), " " | ": ")
                && caps(k + 1)
                && gap(k + 1) == " "
                && caps(k + 2)
            {
                warn(k + 1, k + 2);
            }
            // Jane Doe, Manager / John Smith (CEO) / Jane Doe - Director
            let sep_before = |g: String| matches!(g.as_str(), ", " | " - " | " (");
            if k >= 2 && sep_before(gap(k - 1)) && caps(k - 1) && caps(k - 2) && gap(k - 2) == " " {
                warn(k - 2, k - 1);
            }
        }
    }
    out
}
