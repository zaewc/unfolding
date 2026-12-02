-- Third-party and age attestations on storage consent (#304, design in
-- docs/security/developer-data-privacy.md, "소유자 결정 (2026-12-01)").
-- Nullable columns on the append-only consent_records (not a companion table):
-- the attestations are made in the same act as the grant and are read together
-- with the item's latest row, so one row keeps them atomic. Existing rows keep
-- NULL and therefore never satisfy the new upload requirement; the user must
-- grant storage again. The BEFORE UPDATE trigger from the create migration
-- covers the new columns, so rows stay immutable.
-- The age column only records "user confirmed they are 14 or older" as a
-- timestamp; no birth date or age number is stored anywhere.

ALTER TABLE consent_records
    ADD COLUMN third_party_attested_at timestamptz,
    ADD COLUMN age_14_plus_attested_at timestamptz,
    ADD CONSTRAINT consent_records_attestations_check CHECK (
        (item = 'storage' AND action = 'granted')
        OR (third_party_attested_at IS NULL AND age_14_plus_attested_at IS NULL)
    );
