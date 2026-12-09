//! #63 레슨 stale 판정과 재생성 순서.
//!
//! 레슨이 게시될 때 참조한 파일의 내용 hash와 현재 hash를 비교해 하나라도 다르거나 사라졌으면
//! stale이다. 순수 함수만 둔다. 진척도는 읽기만 하고 바꾸지 않는다: 과거 Verified와 완료는
//! 그대로 두고 Verified였던 레슨에만 `needs_review`를 켠다(domain-model.md 불변 조건 5).
//! 재생성은 학습이 더 진행된 레슨부터 한다. 사용자가 쌓은 진척이 걸린 쪽이 먼저다.

use std::collections::BTreeMap;

use serde::Serialize;

use super::mastery::Stage;

/// 경로 → 내용 SHA-256.
pub type Hashes = BTreeMap<String, [u8; 32]>;

pub struct LessonState<'a> {
    pub id: &'a str,
    /// 게시 시점에 레슨이 참조한 파일의 hash.
    pub referenced: &'a Hashes,
    /// 사용자 진행 단계. 사용자별로 호출한다.
    pub stage: Stage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stale {
    pub id: String,
    /// 바뀌었거나 사라진 참조 경로(정렬).
    pub changed: Vec<String>,
    /// 검증을 마친 레슨이라 사용자가 다시 확인해야 한다.
    pub needs_review: bool,
}

/// stale인 레슨만, 재생성 우선순위 순서(진행 단계 높은 순, 같으면 ID순)로 돌려준다.
pub fn plan(lessons: &[LessonState], current: &Hashes) -> Vec<Stale> {
    let mut stale: Vec<(Stage, Stale)> = lessons
        .iter()
        .filter_map(|l| {
            let changed: Vec<String> = l
                .referenced
                .iter()
                .filter(|(path, hash)| current.get(*path) != Some(*hash))
                .map(|(path, _)| path.clone())
                .collect();
            (!changed.is_empty()).then(|| {
                let s = Stale {
                    id: l.id.to_owned(),
                    changed,
                    needs_review: l.stage == Stage::Verified,
                };
                (l.stage, s)
            })
        })
        .collect();
    stale.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.id.cmp(&y.id)));
    stale.into_iter().map(|(_, s)| s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hashes(items: &[(&str, u8)]) -> Hashes {
        items
            .iter()
            .map(|(p, b)| ((*p).to_owned(), [*b; 32]))
            .collect()
    }

    #[test]
    fn stale_lessons_are_ordered_and_only_verified_needs_review() {
        let a = hashes(&[("a.ts", 1)]);
        let b = hashes(&[("a.ts", 1), ("b.ts", 1)]);
        let current = hashes(&[("a.ts", 2)]); // a.ts 변경, b.ts 삭제
        let lessons = [
            LessonState {
                id: "l1",
                referenced: &a,
                stage: Stage::Learning,
            },
            LessonState {
                id: "l2",
                referenced: &b,
                stage: Stage::Verified,
            },
            LessonState {
                id: "l3",
                referenced: &hashes(&[("c.ts", 1)]),
                stage: Stage::Verified,
            },
            LessonState {
                id: "l4",
                referenced: &current,
                stage: Stage::Verified,
            },
        ];
        let out = plan(&lessons, &hashes(&[("a.ts", 2), ("c.ts", 1)]));
        let ids: Vec<_> = out.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["l2", "l1"]);
        assert_eq!(out[0].changed, ["a.ts", "b.ts"]);
        assert!(out[0].needs_review);
        assert!(!out[1].needs_review);
    }
}
