//! Deterministic PII masking (#270). Matching runs on a 1:1 normalized copy of
//! the text (full-width digits and punctuation folded to ASCII) so every range
//! is a char offset into the original.
//!
//! Decisions:
//! - URLs: every http(s)/www link and bare profile-host link is masked, repository
//!   URLs included, because a link names its owner.
//! - Resident ID: shape (6 digits + 7 digits, optional separator) with a real
//!   calendar date and a 1-8 gender digit. The check digit is not required: newer
//!   numbers and typos fail it, and over-masking is the safe direction.
//! - Card: 13-19 digits (single group: 15+) that pass Luhn. Account: 10-14 digits
//!   only within 16 chars before a keyword (계좌/account/acct/입금/송금) on one line.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::ops::Range;

use super::residual::{self, Warning};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Email,
    Phone,
    ResidentId,
    Url,
    CardOrAccount,
    UserIdentifier,
}

impl Kind {
    const ALL: [Kind; 6] = [
        Self::Email,
        Self::Phone,
        Self::ResidentId,
        Self::Url,
        Self::CardOrAccount,
        Self::UserIdentifier,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Email => "EMAIL",
            Self::Phone => "PHONE",
            Self::ResidentId => "RRN",
            Self::Url => "URL",
            Self::CardOrAccount => "CARD_OR_ACCOUNT",
            Self::UserIdentifier => "USER",
        }
    }
}

/// Caller-supplied strings to mask exactly (own name, address). Matching is
/// case-insensitive. Entries under 2 chars (Hangul) or 3 chars (other) are ignored.
#[derive(Clone, Default)]
pub struct Identifiers(Vec<Vec<char>>);

impl Identifiers {
    pub fn new<I, S>(values: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut out: Vec<Vec<char>> = values
            .into_iter()
            .map(|v| lower(&v.as_ref().trim().chars().collect::<Vec<_>>()))
            .filter(|v| {
                v.len()
                    >= if v.iter().any(|&c| is_hangul(c)) {
                        2
                    } else {
                        3
                    }
            })
            .collect();
        out.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
        out.dedup();
        Self(out)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Identifiers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Identifiers {{ count: {} }}", self.0.len())
    }
}

impl fmt::Display for Identifiers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Identifiers({})", self.0.len())
    }
}

/// One replacement. `Debug`/`Display` print kind and ranges only.
#[derive(Clone, PartialEq, Eq)]
pub struct Replacement {
    pub kind: Kind,
    /// Char offsets in the original text.
    pub original_range: Range<usize>,
    /// Char offsets of the placeholder in the masked text.
    pub masked_range: Range<usize>,
    pub placeholder: String,
}

impl fmt::Debug for Replacement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Replacement {{ kind: {:?}, original: {:?}, masked: {:?} }}",
            self.kind, self.original_range, self.masked_range
        )
    }
}

impl fmt::Display for Replacement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {}..{}",
            self.kind.label(),
            self.original_range.start,
            self.original_range.end
        )
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Masked {
    pub text: String,
    pub replacements: Vec<Replacement>,
    pub counts_by_kind: BTreeMap<Kind, usize>,
    pub warnings: Vec<Warning>,
}

impl fmt::Debug for Masked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Masked {{ chars: {}, counts: {:?}, warnings: {} }}",
            self.text.chars().count(),
            self.counts_by_kind,
            self.warnings.len()
        )
    }
}

impl fmt::Display for Masked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts: Vec<String> = self
            .counts_by_kind
            .iter()
            .map(|(k, n)| format!("{}={n}", k.label()))
            .collect();
        write!(
            f,
            "masked [{}], warnings={}",
            parts.join(" "),
            self.warnings.len()
        )
    }
}

impl Masked {
    /// Maps a char range of the masked text to the original text. A bound inside a
    /// placeholder widens to the whole original value. `None` if out of bounds.
    pub fn to_original_range(&self, r: Range<usize>) -> Option<Range<usize>> {
        if r.start > r.end || r.end > self.text.chars().count() {
            return None;
        }
        let map = |pos: usize, is_end: bool| {
            let mut delta: isize = 0;
            for rep in &self.replacements {
                let m = &rep.masked_range;
                if m.end <= pos {
                    delta += rep.original_range.len() as isize - m.len() as isize;
                } else if m.start < pos || (!is_end && m.start == pos) {
                    return if is_end {
                        rep.original_range.end
                    } else {
                        rep.original_range.start
                    };
                } else {
                    break;
                }
            }
            (pos as isize + delta) as usize
        };
        Some(map(r.start, false)..map(r.end, true))
    }
}

pub fn mask(text: &str, identifiers: &Identifiers) -> Masked {
    let orig: Vec<char> = text.chars().collect();
    let mut sc = Scan {
        norm: orig.iter().map(|&c| fold(c)).collect(),
        claimed: vec![false; orig.len()],
        hits: Vec::new(),
    };
    let mut counters = protect_placeholders(&orig, &mut sc.claimed);
    scan_emails(&mut sc);
    scan_urls(&mut sc);
    scan_users(&mut sc, identifiers);
    scan_numbers(&mut sc);
    let mut hits = std::mem::take(&mut sc.hits);
    hits.sort_by_key(|h| h.start);

    let mut names: HashMap<(Kind, String), String> = HashMap::new();
    let (mut out, mut replacements, mut at, mut out_len) = (String::new(), Vec::new(), 0, 0);
    for h in hits {
        out.extend(&orig[at..h.start]);
        out_len += h.start - at;
        let n = counters.entry(h.kind).or_insert(0);
        let placeholder = names
            .entry((h.kind, h.key))
            .or_insert_with(|| {
                *n += 1;
                format!("[{}_{}]", h.kind.label(), n)
            })
            .clone();
        let plen = placeholder.chars().count();
        out.push_str(&placeholder);
        replacements.push(Replacement {
            kind: h.kind,
            original_range: h.start..h.end,
            masked_range: out_len..out_len + plen,
            placeholder,
        });
        out_len += plen;
        at = h.end;
    }
    out.extend(&orig[at..]);

    let mut counts_by_kind = BTreeMap::new();
    let mut claimed = vec![false; orig.len()];
    for r in &replacements {
        *counts_by_kind.entry(r.kind).or_insert(0) += 1;
        claimed[r.original_range.clone()].fill(true);
    }
    let warnings = residual::scan(&orig, &claimed);
    Masked {
        text: out,
        replacements,
        counts_by_kind,
        warnings,
    }
}

struct Hit {
    kind: Kind,
    start: usize,
    end: usize,
    key: String,
}

struct Scan {
    norm: Vec<char>,
    claimed: Vec<bool>,
    hits: Vec<Hit>,
}

impl Scan {
    fn claim(&mut self, kind: Kind, start: usize, end: usize, key: String) -> bool {
        if start >= end || self.claimed[start..end].iter().any(|&c| c) {
            return false;
        }
        self.claimed[start..end].fill(true);
        self.hits.push(Hit {
            kind,
            start,
            end,
            key,
        });
        true
    }
}

fn is_hangul(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

/// 1:1 fold of full-width forms to ASCII so offsets stay aligned.
fn fold(c: char) -> char {
    let shifted = |base: char, to: u32| char::from_u32(c as u32 - base as u32 + to).unwrap_or(c);
    match c {
        '０'..='９' => shifted('０', 0x30),
        'Ａ'..='Ｚ' => shifted('Ａ', 0x41),
        'ａ'..='ｚ' => shifted('ａ', 0x61),
        '＋' => '+',
        '－' | '‐' | '–' | '−' => '-',
        '．' => '.',
        '＠' => '@',
        '\u{3000}' | '\u{00A0}' => ' ',
        _ => c,
    }
}

fn lower(v: &[char]) -> Vec<char> {
    v.iter()
        .map(|&c| {
            let mut l = c.to_lowercase();
            if l.len() == 1 {
                l.next().unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}

/// Existing `[LABEL_n]` placeholders are never re-masked; new numbering continues after them.
fn protect_placeholders(orig: &[char], claimed: &mut [bool]) -> HashMap<Kind, usize> {
    let mut counters = HashMap::new();
    for i in 0..orig.len() {
        if orig[i] != '[' {
            continue;
        }
        let Some(len) = orig[i..].iter().take(24).position(|&c| c == ']') else {
            continue;
        };
        let inner: String = orig[i + 1..i + len].iter().collect();
        let Some((label, num)) = inner.rsplit_once('_') else {
            continue;
        };
        let (Some(kind), Ok(n)) = (
            Kind::ALL.iter().find(|k| k.label() == label),
            num.parse::<usize>(),
        ) else {
            continue;
        };
        claimed[i..=i + len].fill(true);
        let e = counters.entry(*kind).or_insert(0);
        *e = (*e).max(n);
    }
    counters
}

fn key_of(norm: &[char], s: usize, e: usize) -> String {
    lower(&norm[s..e])
        .into_iter()
        .filter(|c| *c != '\n')
        .collect()
}

fn scan_emails(sc: &mut Scan) {
    let n = sc.norm.len();
    for i in 0..n {
        if sc.norm[i] != '@' {
            continue;
        }
        let local = |c: char| c.is_ascii_alphanumeric() || "._%+-".contains(c);
        let mut s = i;
        loop {
            if s > 0 && local(sc.norm[s - 1]) {
                s -= 1;
            } else if s > 1
                && sc.norm[s - 1] == '\n'
                && local(sc.norm[s - 2])
                && "@._+-".contains(sc.norm[s])
            {
                // Run split by a line break right at a separator: `name\n@host`.
                s -= 1;
            } else {
                break;
            }
        }
        let dom = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-';
        let mut e = i + 1;
        while e < n {
            if dom(sc.norm[e]) {
                e += 1;
            } else if sc.norm[e] == '\n'
                && e + 1 < n
                && dom(sc.norm[e + 1])
                && (sc.norm[e - 1] == '@' || sc.norm[e + 1] == '.')
            {
                // `@\nhost` or `host\n.com`.
                e += 1;
            } else {
                break;
            }
        }
        while e > i + 1 && matches!(sc.norm[e - 1], '.' | '-') {
            e -= 1;
        }
        let domain = &sc.norm[i + 1..e];
        let tld_ok = domain.iter().rposition(|&c| c == '.').is_some_and(|p| {
            domain.len() > p + 2 && domain[p + 1..].iter().all(|c| c.is_ascii_alphabetic())
        });
        if s < i && tld_ok {
            let key = key_of(&sc.norm, s, e);
            sc.claim(Kind::Email, s, e, key);
        }
    }
}

const URL_PREFIXES: [&str; 9] = [
    "https://",
    "http://",
    "www.",
    "github.com/",
    "gitlab.com/",
    "linkedin.com/",
    "bitbucket.org/",
    "velog.io/",
    "notion.so/",
];

fn url_char(c: char) -> bool {
    c.is_ascii_graphic() && !"<>\"'`[]{}|\\".contains(c)
}

/// True when the line break at `e` looks like a hard wrap inside a URL: the link
/// continues on the next line with a separator, or the previous line ended in one
/// and the next token looks like a host or path (contains `.` or `/`).
fn wrapped_url_break(norm: &[char], e: usize) -> bool {
    if norm[e] != '\n' || e == 0 || e + 1 >= norm.len() || !url_char(norm[e + 1]) {
        return false;
    }
    let (prev, next) = (norm[e - 1], norm[e + 1]);
    if "-_./?&=#%".contains(next) {
        return e + 2 < norm.len() && url_char(norm[e + 2]);
    }
    if "./-_=&?#".contains(prev) {
        return norm[e + 1..]
            .iter()
            .take_while(|&&c| url_char(c))
            .any(|&c| c == '.' || c == '/');
    }
    false
}

fn scan_urls(sc: &mut Scan) {
    let n = sc.norm.len();
    for i in 0..n {
        if i > 0 && (sc.norm[i - 1].is_ascii_alphanumeric() || "@./-:".contains(sc.norm[i - 1])) {
            continue;
        }
        let Some(plen) = URL_PREFIXES.iter().find_map(|p| {
            let pc: Vec<char> = p.chars().collect();
            (i + pc.len() <= n && lower(&sc.norm[i..i + pc.len()]) == pc).then_some(pc.len())
        }) else {
            continue;
        };
        let mut e = i + plen;
        while e < n && (url_char(sc.norm[e]) || wrapped_url_break(&sc.norm, e)) {
            e += 1;
        }
        while e > i + plen && ".,:;!?()".contains(sc.norm[e - 1]) {
            e -= 1;
        }
        let key = key_of(&sc.norm, i, e);
        sc.claim(Kind::Url, i, e, key);
    }
}

fn scan_users(sc: &mut Scan, ids: &Identifiers) {
    let low = lower(&sc.norm);
    let edge = |c: char| c.is_ascii_alphanumeric();
    for id in &ids.0 {
        let mut i = 0;
        while i + id.len() <= low.len() {
            let end = i + id.len();
            let left = !edge(id[0]) || i == 0 || !edge(low[i - 1]);
            let right = !edge(id[id.len() - 1]) || end == low.len() || !edge(low[end]);
            if low[i..end] == id[..]
                && left
                && right
                && sc.claim(Kind::UserIdentifier, i, end, id.iter().collect())
            {
                i = end;
            } else {
                i += 1;
            }
        }
    }
}

type Group = (usize, usize);

/// Digit groups chained by short separators (space, - . ( ) and a line break).
/// A run whose digits touch a letter (hashes, versions like `1a`) is dropped.
fn digit_runs(norm: &[char]) -> Vec<Vec<Group>> {
    let (n, mut i, mut runs) = (norm.len(), 0, Vec::new());
    let sep = |c: char| " -.()\n\r".contains(c);
    while i < n {
        if !(norm[i].is_ascii_digit() && (i == 0 || !norm[i - 1].is_ascii_alphanumeric())) {
            i += 1;
            continue;
        }
        let (mut groups, mut tainted) = (Vec::new(), false);
        loop {
            let s = i;
            while i < n && norm[i].is_ascii_digit() {
                i += 1;
            }
            tainted |= i < n && norm[i].is_ascii_alphabetic();
            groups.push((s, i));
            let mut j = i;
            while j < n && j - i < 3 && sep(norm[j]) {
                j += 1;
            }
            if tainted || j == i || j >= n || !norm[j].is_ascii_digit() {
                break;
            }
            i = j;
        }
        if !tainted {
            runs.push(groups);
        }
    }
    runs
}

fn scan_numbers(sc: &mut Scan) {
    for run in digit_runs(&sc.norm) {
        let mut s = 0;
        while s < run.len() {
            let step = match_at(sc, &run[s..], s == 0).and_then(|(used, kind, key)| {
                sc.claim(kind, run[s].0, run[s + used - 1].1, key)
                    .then_some(used)
            });
            s += step.unwrap_or(1);
        }
    }
}

fn match_at(sc: &Scan, g: &[Group], first: bool) -> Option<(usize, Kind, String)> {
    let d: Vec<String> = g
        .iter()
        .map(|&(s, e)| sc.norm[s..e].iter().collect())
        .collect();
    let start = g[0].0;
    let before = |k: usize, c: char| start >= k && sc.norm[start - k] == c;
    let plus = first && (before(1, '+') || (before(1, '(') && before(2, '+')));
    if let Some(used) = resident_id(&d) {
        return Some((used, Kind::ResidentId, d[..used].concat()));
    }
    if let Some((used, key)) = phone(&d, plus) {
        return Some((used, Kind::Phone, key));
    }
    if let Some(used) = card(&d) {
        return Some((used, Kind::CardOrAccount, d[..used].concat()));
    }
    let line_start = (start.saturating_sub(16)..start)
        .rev()
        .take_while(|&p| sc.norm[p] != '\n')
        .last()
        .unwrap_or(start);
    let window: String = lower(&sc.norm[line_start..start]).into_iter().collect();
    if ["계좌", "account", "acct", "입금", "송금"]
        .iter()
        .any(|k| window.contains(k))
    {
        return account(&d).map(|used| (used, Kind::CardOrAccount, d[..used].concat()));
    }
    None
}

fn resident_id(d: &[String]) -> Option<usize> {
    let (all, used) = if d[0].len() == 13 {
        (d[0].clone(), 1)
    } else if d.len() > 1 && d[0].len() == 6 && d[1].len() == 7 {
        (d[0].clone() + &d[1], 2)
    } else {
        return None;
    };
    let num = |r: Range<usize>| all[r].parse::<u32>().unwrap_or(0);
    let (month, day) = (num(2..4), num(4..6));
    let max_day = match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    };
    let gender = all[6..7].chars().next()?;
    ((1..=max_day).contains(&day) && ('1'..='8').contains(&gender)).then_some(used)
}

const MOBILE: [&str; 6] = ["010", "011", "016", "017", "018", "019"];
const AREAS: [&str; 18] = [
    "02", "031", "032", "033", "041", "042", "043", "044", "051", "052", "053", "054", "055",
    "061", "062", "063", "064", "070",
];

/// Korean mobile/landline numbers, also `+82` forms (with optional `(0)`).
fn phone(d: &[String], plus: bool) -> Option<(usize, String)> {
    let (skip, mut national): (usize, Vec<String>) = if plus && d[0] == "82" {
        let zero = usize::from(d.get(1).is_some_and(|z| z == "0"));
        (1 + zero, d[1 + zero..].to_vec())
    } else if plus && d[0].len() > 8 && d[0].starts_with("82") {
        (0, vec![d[0][2..].to_string()])
    } else if plus {
        return None;
    } else {
        (0, d.to_vec())
    };
    let first = national.first_mut()?;
    if plus && !first.starts_with('0') {
        first.insert(0, '0');
    }
    let area = |a: &str| MOBILE.contains(&a) || AREAS.contains(&a);
    let used = if area(&national[0])
        && national.len() >= 3
        && (3..=4).contains(&national[1].len())
        && national[2].len() == 4
    {
        3
    } else if area(&national[0]) && national.len() >= 2 && (7..=8).contains(&national[1].len()) {
        2
    } else if (9..=11).contains(&national[0].len())
        && national[0].is_char_boundary(3)
        && (area(&national[0][..3]) || area(&national[0][..2]))
    {
        1
    } else {
        return None;
    };
    Some((skip + used, national[..used].concat()))
}

fn luhn(s: &str) -> bool {
    let sum: u32 = s
        .chars()
        .rev()
        .enumerate()
        .map(|(i, c)| {
            let v = c.to_digit(10).unwrap_or(0);
            if i % 2 == 1 {
                v * 2 / 10 + v * 2 % 10
            } else {
                v
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// Longest prefix of groups that looks like a card number and passes Luhn.
fn card(d: &[String]) -> Option<usize> {
    (1..=d.len()).rev().find(|&k| {
        let all = d[..k].concat();
        (13..20).contains(&all.len())
            && d[..k].iter().all(|g| g.len() >= 4)
            && (k > 1 || all.len() >= 15)
            && luhn(&all)
    })
}

fn account(d: &[String]) -> Option<usize> {
    (1..=d.len())
        .rev()
        .find(|&k| (10..15).contains(&d[..k].concat().len()) && d[..k].iter().all(|g| g.len() >= 2))
}
