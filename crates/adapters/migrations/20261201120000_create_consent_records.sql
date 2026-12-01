-- Append-only consent records (#252, design in docs/security/developer-data-privacy.md,
-- "첫 업로드 동의 설계 (#241)"). One row per decision; the current state of an
-- item is its latest row (highest seq). Rows are never updated or deleted by the
-- application; deleting the user cascades. No document text, file names or free
-- text are stored: scope is an opaque identifier or hash of the provider, model,
-- data kind, country and retention values the user was shown.
-- A user's consent generation is the number of 'withdrawn' rows they have, so it
-- only ever increases and a withdrawal invalidates work started before it.

CREATE TABLE consent_records (
    seq              bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_id          uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    item             text        NOT NULL CHECK (item IN ('storage', 'analysis', 'ai_text', 'ai_image')),
    action           text        NOT NULL CHECK (action IN ('granted', 'withdrawn')),
    consent_revision integer     NOT NULL CHECK (consent_revision >= 1),
    notice_version   integer     NOT NULL CHECK (notice_version >= 1),
    scope            text        NOT NULL CHECK (scope ~ '^[A-Za-z0-9_.:-]{1,128}$'),
    created_at       timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX consent_records_user_item_idx ON consent_records (user_id, item, seq DESC);

CREATE FUNCTION consent_records_reject_update() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'consent_records is append-only';
END;
$$;

CREATE TRIGGER consent_records_append_only
    BEFORE UPDATE ON consent_records
    FOR EACH ROW EXECUTE FUNCTION consent_records_reject_update();
