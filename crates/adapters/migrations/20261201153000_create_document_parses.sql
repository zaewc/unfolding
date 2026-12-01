-- Parse outcome of one stored document (#291). One row per document version;
-- a new parse replaces it. The extracted page text is stored only as AES-256-GCM
-- ciphertext (envelope cipher, context = user id + document id); every other
-- column is a number, a state or a stable code, never text. The row is removed
-- with its document (expiry, storage-consent withdrawal) and with the user, and
-- by withdrawal of analysis consent (consent_store).

CREATE TABLE document_parses (
    document_id    uuid        PRIMARY KEY REFERENCES document_versions (id) ON DELETE CASCADE,
    user_id        uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    state          text        NOT NULL CHECK (state IN (
                       'parsed', 'partial', 'unsupported_scanned', 'rejected_encrypted',
                       'rejected_limit', 'rejected_corrupt', 'parse_failed')),
    parser_version text        NOT NULL CHECK (parser_version <> ''),
    page_count     integer     CHECK (page_count >= 0),
    -- Coverage of pages that yielded text: parallel arrays of page index and
    -- non-whitespace character count.
    coverage_pages integer[]   NOT NULL DEFAULT '{}',
    coverage_chars integer[]   NOT NULL DEFAULT '{}',
    missing_pages  integer[]   NOT NULL DEFAULT '{}',
    warnings       text[]      NOT NULL DEFAULT '{}',
    limit_kind     text        CHECK (limit_kind IN
                       ('pages', 'decompressed_bytes', 'objects', 'time')),
    key_id         text        CHECK (key_id <> ''),
    wrapped_key    bytea,
    ciphertext     bytea,
    created_at     timestamptz NOT NULL DEFAULT now(),
    CHECK (cardinality(coverage_pages) = cardinality(coverage_chars)),
    CHECK ((state IN ('parsed', 'partial')) = (ciphertext IS NOT NULL)),
    CHECK ((ciphertext IS NOT NULL) = (key_id IS NOT NULL AND wrapped_key IS NOT NULL)),
    CHECK ((state = 'rejected_limit') = (limit_kind IS NOT NULL))
);

CREATE INDEX document_parses_user_idx ON document_parses (user_id);
