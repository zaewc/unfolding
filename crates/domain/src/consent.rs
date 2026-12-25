//! Per-user consent records and the gate other modules ask before using data (#252).
//!
//! Five separate items; one never implies another. The four document items form a chain;
//! `AiCode` stands alone, so repository code needs no document consent (#614). Records are append-only and
//! carry no document text or free text, only opaque identifiers and versions.
//! Design: docs/security/developer-data-privacy.md ("첫 업로드 동의 설계 (#241)").

use std::fmt;
use std::future::Future;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConsentItem {
    /// C1: encrypted storage of uploaded documents.
    Storage,
    /// C2: server-side parsing and candidate extraction.
    Analysis,
    /// C3: masked text sent to the external AI provider.
    AiText,
    /// C4: page images sent to the external AI provider.
    AiImage,
    /// Repository code sent to the external AI provider. A transfer also needs the
    /// Project's own consent (#558).
    AiCode,
}

impl ConsentItem {
    /// The document chain in order (each item requires every earlier one), then `AiCode`.
    pub const ALL: [Self; 5] = [
        Self::Storage,
        Self::Analysis,
        Self::AiText,
        Self::AiImage,
        Self::AiCode,
    ];
    /// The items without a prerequisite. Withdrawing these withdraws everything.
    pub const ROOTS: [Self; 2] = [Self::Storage, Self::AiCode];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Storage => "storage",
            Self::Analysis => "analysis",
            Self::AiText => "ai_text",
            Self::AiImage => "ai_image",
            Self::AiCode => "ai_code",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|item| item.as_str() == value)
    }

    /// The item that must be currently granted first (C1 -> C2 -> C3 -> C4; none for code).
    pub fn prerequisite(self) -> Option<Self> {
        match self {
            Self::Storage | Self::AiCode => None,
            Self::Analysis => Some(Self::Storage),
            Self::AiText => Some(Self::Analysis),
            Self::AiImage => Some(Self::AiText),
        }
    }

    /// This item and every item that depends on it.
    pub fn with_dependents(self) -> &'static [Self] {
        let code = Self::AiCode.index();
        match self {
            Self::AiCode => &Self::ALL[code..],
            _ => &Self::ALL[self.index()..code],
        }
    }

    /// The assertions a grant of this item must carry; they are stored with it.
    pub const fn required_attestations(self) -> Attestations {
        Attestations {
            third_party: matches!(self, Self::Storage),
            age_14_plus: matches!(self, Self::Storage | Self::AiCode),
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|i| *i == self).expect("listed")
    }
}

/// The latest decision for one item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemState {
    pub granted: bool,
    /// Monotonic per item; a new value means the user must consent again.
    pub revision: i32,
    pub notice_version: i32,
    /// Opaque scope identifier or hash the user consented to.
    pub scope: String,
    /// The user checked the third-party-information attestation with this record.
    pub third_party_attested: bool,
    /// The user confirmed being 14 or older with this record (assertion only).
    pub age_14_plus_attested: bool,
}

/// The assertions some grants must carry (#304, #614): both for storage, the age for
/// code. Booleans only: no birth date or age is ever recorded, and the wording is
/// pending legal review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Attestations {
    pub third_party: bool,
    pub age_14_plus: bool,
}

impl Attestations {
    pub const BOTH: Self = Self {
        third_party: true,
        age_14_plus: true,
    };

    pub fn covers(self, required: Self) -> bool {
        (self.third_party || !required.third_party) && (self.age_14_plus || !required.age_14_plus)
    }
}

/// A user's current consents plus their withdrawal generation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Snapshot {
    items: [Option<ItemState>; 5],
    /// Number of withdrawals so far; only ever increases.
    pub generation: i64,
}

impl Snapshot {
    pub fn new(
        states: impl IntoIterator<Item = (ConsentItem, ItemState)>,
        generation: i64,
    ) -> Self {
        let mut snapshot = Self {
            generation,
            ..Self::default()
        };
        for (item, state) in states {
            snapshot.items[item.index()] = Some(state);
        }
        snapshot
    }

    pub fn state(&self, item: ConsentItem) -> Option<&ItemState> {
        self.items[item.index()].as_ref()
    }

    pub fn is_granted(&self, item: ConsentItem) -> bool {
        self.state(item).is_some_and(|s| s.granted)
    }

    /// Whether the current storage record is granted and carries both attestations.
    /// Records written before #304 carry neither, so they never satisfy this.
    pub fn storage_attested(&self) -> bool {
        self.state(ConsentItem::Storage)
            .is_some_and(|s| s.granted && s.third_party_attested && s.age_14_plus_attested)
    }
}

/// Server-side switch for external AI transfer. Off by default; turning it on
/// needs the written provider source (#99) and the legal review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Gate {
    pub external_ai_enabled: bool,
    /// Separate approval for C4 (#369). The #99 approval covers masked code excerpts
    /// only, so this stays off even when `external_ai_enabled` is on.
    pub external_image_enabled: bool,
}

impl Gate {
    /// Whether `item` may be used now: it and its whole prerequisite chain are
    /// currently granted, and external items additionally need the gate flag. Records never
    /// open a closed gate.
    pub fn can_use(&self, snapshot: &Snapshot, item: ConsentItem) -> bool {
        if !self.allows(item) {
            return false;
        }
        let mut current = Some(item);
        while let Some(i) = current {
            if !snapshot.is_granted(i) {
                return false;
            }
            current = i.prerequisite();
        }
        true
    }

    /// Whether the switches open `item` at all, before any record is looked at.
    pub const fn allows(&self, item: ConsentItem) -> bool {
        match item {
            ConsentItem::AiText | ConsentItem::AiCode => self.external_ai_enabled,
            ConsentItem::AiImage => self.external_ai_enabled && self.external_image_enabled,
            ConsentItem::Storage | ConsentItem::Analysis => true,
        }
    }

    /// The permit the AI gateway requires (#511): only for external items, and only while
    /// [`Gate::can_use`] holds. Mint it from a snapshot read just before the call,
    /// so a withdrawal or a switch turned off stops queued work.
    pub fn permit(&self, snapshot: &Snapshot, item: ConsentItem) -> Option<TransferPermit> {
        let external = !matches!(item, ConsentItem::Storage | ConsentItem::Analysis);
        (external && self.can_use(snapshot, item)).then_some(TransferPermit { item })
    }

    /// A permit for synthetic, non-user data only (operator evals and tests): the
    /// switches still decide, but no consent record is checked. This bypasses
    /// consent, so production jobs must not call it; never use it for repository
    /// or user content. CI (`scripts/check_permit_synthetic.py`) fails on any use in
    /// `crates/*/src`; call it only from `tests/` and eval tools.
    pub const fn permit_synthetic(&self, item: ConsentItem) -> Option<TransferPermit> {
        match item {
            ConsentItem::Storage | ConsentItem::Analysis => None,
            _ if self.allows(item) => Some(TransferPermit { item }),
            _ => None,
        }
    }

    /// Whether a document may be stored now: storage is usable and its current
    /// record carries both attestations (#304).
    pub fn can_store(&self, snapshot: &Snapshot) -> bool {
        self.can_use(snapshot, ConsentItem::Storage) && snapshot.storage_attested()
    }
}

/// Proof that [`Gate`] allowed an external AI transfer of `item`. Only `Gate`
/// methods mint it. It has no expiry, so by convention jobs mint it at call time
/// and never store or queue it.
///
/// ```compile_fail
/// use unfolding_domain::consent::{ConsentItem, TransferPermit};
/// let forged = TransferPermit { item: ConsentItem::AiText };
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferPermit {
    item: ConsentItem,
}

impl TransferPermit {
    pub fn item(self) -> ConsentItem {
        self.item
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsentError {
    /// A grant without the attestations its item requires.
    AttestationRequired,
    /// The prerequisite item is not currently granted.
    PrerequisiteMissing,
    /// The scope or notice version is not a valid identifier.
    Invalid,
    Unavailable,
}

impl fmt::Display for ConsentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AttestationRequired => "consent needs its attestations",
            Self::PrerequisiteMissing => "prerequisite consent is not granted",
            Self::Invalid => "invalid consent scope or notice version",
            Self::Unavailable => "consent store unavailable",
        })
    }
}

impl std::error::Error for ConsentError {}

/// Scope values are opaque identifiers, never free text.
pub fn valid_scope(scope: &str) -> bool {
    (1..=128).contains(&scope.len())
        && scope
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.:-".contains(&c))
}

/// Port: append-only consent storage. There is deliberately no update or delete.
pub trait ConsentStore {
    type UserId: Copy + Send + Sync;

    fn snapshot(
        &self,
        user: Self::UserId,
    ) -> impl Future<Output = Result<Snapshot, ConsentError>> + Send;

    /// Records a grant. The revision is 1 for a first grant and goes up when the
    /// scope differs from the item's previous record; a changed notice version
    /// alone keeps the revision. Granting an already granted item with the same
    /// scope and notice version appends nothing. Requires the prerequisite granted.
    ///
    /// A grant needs its [`ConsentItem::required_attestations`] (`AttestationRequired`
    /// otherwise). Re-granting with unchanged scope and notice version appends a
    /// record (same revision) only when the current one lacks them. Attestations
    /// the item does not require are ignored and not stored.
    fn grant_attested(
        &self,
        user: Self::UserId,
        item: ConsentItem,
        scope: &str,
        notice_version: i32,
        attestations: Attestations,
    ) -> impl Future<Output = Result<Snapshot, ConsentError>> + Send;

    /// [`ConsentStore::grant_attested`] without attestations: refused where one is required.
    fn grant(
        &self,
        user: Self::UserId,
        item: ConsentItem,
        scope: &str,
        notice_version: i32,
    ) -> impl Future<Output = Result<Snapshot, ConsentError>> + Send {
        self.grant_attested(user, item, scope, notice_version, Attestations::default())
    }

    /// Records a withdrawal immediately, and withdraws every dependent item that is
    /// still granted so re-granting an earlier item never silently revives a later
    /// one. Withdrawing an item that is not granted appends nothing.
    fn withdraw(
        &self,
        user: Self::UserId,
        item: ConsentItem,
    ) -> impl Future<Output = Result<Snapshot, ConsentError>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;
    use ConsentItem::*;

    fn granted(items: &[ConsentItem]) -> Snapshot {
        Snapshot::new(
            items.iter().map(|i| {
                (
                    *i,
                    ItemState {
                        granted: true,
                        revision: 1,
                        notice_version: 1,
                        scope: "s".into(),
                        third_party_attested: true,
                        age_14_plus_attested: true,
                    },
                )
            }),
            0,
        )
    }

    const OPEN: Gate = Gate {
        external_ai_enabled: true,
        external_image_enabled: true,
    };

    #[test]
    fn names_round_trip_and_chain_is_linear() {
        for item in ConsentItem::ALL {
            assert_eq!(ConsentItem::parse(item.as_str()), Some(item));
        }
        assert_eq!(ConsentItem::parse("C1"), None);
        assert_eq!(AiImage.prerequisite(), Some(AiText));
        assert_eq!(Storage.prerequisite(), None);
        assert_eq!(AiText.with_dependents(), &[AiText, AiImage]);
        let reached = ConsentItem::ROOTS
            .map(ConsentItem::with_dependents)
            .concat();
        assert_eq!(reached, ConsentItem::ALL, "the roots reach every item");
    }

    #[test]
    fn code_and_document_consents_are_independent() {
        assert_eq!(AiCode.prerequisite(), None);
        assert_eq!(AiCode.with_dependents(), &[AiCode]);
        let code = granted(&[AiCode]);
        assert!(OPEN.can_use(&code, AiCode) && !OPEN.can_use(&code, AiText));
        assert_eq!(OPEN.permit(&code, AiCode).map(|p| p.item()), Some(AiCode));
        assert!(Gate::default().permit(&code, AiCode).is_none());
        let documents = granted(&[Storage, Analysis, AiText, AiImage]);
        assert!(OPEN.permit(&documents, AiCode).is_none());
    }

    #[test]
    fn nothing_is_usable_by_default() {
        let none = Snapshot::default();
        for item in ConsentItem::ALL {
            assert!(!Gate::default().can_use(&none, item));
            assert!(!OPEN.can_use(&none, item));
        }
    }

    #[test]
    fn prerequisite_chain_is_enforced() {
        assert!(OPEN.can_use(&granted(&[Storage]), Storage));
        assert!(!OPEN.can_use(&granted(&[Analysis]), Analysis));
        assert!(!OPEN.can_use(&granted(&[Storage, AiText]), AiText));
        assert!(OPEN.can_use(&granted(&[Storage, Analysis, AiText]), AiText));
        assert!(!OPEN.can_use(&granted(&[Storage, Analysis, AiText]), AiImage));
        assert!(OPEN.can_use(&granted(&ConsentItem::ALL), AiImage));
    }

    #[test]
    fn external_ai_is_denied_with_every_record_while_the_flag_is_off() {
        let all = granted(&ConsentItem::ALL);
        let closed = Gate::default();
        assert!(closed.can_use(&all, Storage) && closed.can_use(&all, Analysis));
        assert!(!closed.can_use(&all, AiText));
        assert!(!closed.can_use(&all, AiImage));
    }

    #[test]
    fn a_withdrawn_item_blocks_itself_and_dependents() {
        let mut state = granted(&[Storage, Analysis]);
        state.items[Storage.index()].as_mut().unwrap().granted = false;
        assert!(!OPEN.can_use(&state, Storage));
        assert!(!OPEN.can_use(&state, Analysis));
    }

    #[test]
    fn storing_needs_both_attestations_on_the_current_record() {
        let mut state = granted(&[Storage]);
        assert!(OPEN.can_store(&state) && state.storage_attested());
        for (third, age) in [(false, true), (true, false), (false, false)] {
            let s = state.items[Storage.index()].as_mut().unwrap();
            (s.third_party_attested, s.age_14_plus_attested) = (third, age);
            assert!(OPEN.can_use(&state, Storage));
            assert!(!OPEN.can_store(&state) && !state.storage_attested());
        }
        let s = state.items[Storage.index()].as_mut().unwrap();
        (s.third_party_attested, s.age_14_plus_attested, s.granted) = (true, true, false);
        assert!(!OPEN.can_store(&state));
    }

    #[test]
    fn each_item_names_the_attestations_it_needs() {
        let (none, age) = (
            Attestations::default(),
            Attestations {
                age_14_plus: true,
                ..Attestations::default()
            },
        );
        assert!(!age.covers(Storage.required_attestations()));
        assert!(Attestations::BOTH.covers(Storage.required_attestations()));
        assert!(age.covers(AiCode.required_attestations()));
        assert!(!none.covers(AiCode.required_attestations()));
        assert!(none.covers(AiText.required_attestations()));
    }

    #[test]
    fn scope_is_an_identifier_not_text() {
        assert!(valid_scope("jeb:model-1:text:kr:sha256.ab12"));
        assert!(!valid_scope(""));
        assert!(!valid_scope("has space"));
        assert!(!valid_scope(&"a".repeat(129)));
    }

    #[test]
    fn the_image_item_needs_its_own_switch() {
        let all = granted(&ConsentItem::ALL);
        let text_only = Gate {
            external_ai_enabled: true,
            external_image_enabled: false,
        };
        assert!(text_only.can_use(&all, AiText));
        assert!(!text_only.can_use(&all, AiImage));
        assert!(!text_only.allows(AiImage));
        let image_only = Gate {
            external_ai_enabled: false,
            external_image_enabled: true,
        };
        assert!(!image_only.can_use(&all, AiText));
        assert!(!image_only.can_use(&all, AiImage));
        assert!(OPEN.can_use(&all, AiImage));
        assert!(!Gate::default().allows(AiImage));
    }
}
