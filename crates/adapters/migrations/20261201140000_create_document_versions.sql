-- Quarantined, encrypted uploaded documents (#257). Immutable DocumentVersion
-- rows: no file name, no extracted text, no page data. Bytes are stored only as
-- AES-256-GCM ciphertext under a per-row data key wrapped by a master key
-- (same envelope scheme as github_credentials; the context binds user and hash).
-- Rejected uploads are never stored, so `state` has a single value for now; the
-- parser stage adds states later. Rows are deleted by the expiry sweeper
-- (expires_at), by withdrawal of storage consent, and by deleting the user.

CREATE TABLE document_versions (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    sha256      bytea       NOT NULL CHECK (octet_length(sha256) = 32),
    byte_size   bigint      NOT NULL CHECK (byte_size > 0),
    media_type  text        NOT NULL CHECK (media_type = 'application/pdf'),
    state       text        NOT NULL CHECK (state = 'stored'),
    key_id      text        NOT NULL CHECK (key_id <> ''),
    wrapped_key bytea       NOT NULL,
    ciphertext  bytea       NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    expires_at  timestamptz NOT NULL,
    UNIQUE (user_id, sha256)
);

CREATE INDEX document_versions_expires_at_idx ON document_versions (expires_at);
