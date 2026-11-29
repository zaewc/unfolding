-- Envelope-encrypted GitHub user credentials (#34). Only sealed material is
-- stored: ciphertext under a per-row data key, and that key wrapped by a master
-- key named by key_id (the master key itself lives in configuration, never here).
-- Disconnecting deletes the row; deleting the user cascades.

CREATE TABLE github_credentials (
    user_id      uuid        PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    key_id       text        NOT NULL CHECK (key_id <> ''),
    wrapped_key  bytea       NOT NULL,
    ciphertext   bytea       NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    rewrapped_at timestamptz
);

-- Key rotation scans for rows still wrapped by a retired master key.
CREATE INDEX github_credentials_key_id_idx ON github_credentials (key_id);
