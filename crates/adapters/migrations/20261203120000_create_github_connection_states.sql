-- One-use GitHub connection states (#282). Only the SHA-256 of the opaque value
-- is stored; it correlates a callback with the user, session and purpose that
-- started it. It is CSRF protection, not authorization.
CREATE TABLE github_connection_states (
    state_hash      bytea       PRIMARY KEY CHECK (octet_length(state_hash) = 32),
    purpose         text        NOT NULL CHECK (purpose IN ('install', 'reauthorize')),
    user_id         uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    session_id      uuid        NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    -- Unverified hint from the setup callback; only the reauthorize purpose carries it.
    installation_id bigint      CHECK (installation_id > 0),
    created_at      timestamptz NOT NULL DEFAULT now(),
    expires_at      timestamptz NOT NULL,
    consumed_at     timestamptz,
    CHECK ((purpose = 'reauthorize') = (installation_id IS NOT NULL))
);
