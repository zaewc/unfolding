-- GitHub login identity (#28). Matches on GitHub's immutable numeric id, never on
-- email or login (logins can be renamed and reclaimed). Stores no GitHub token.
-- Repository access (installations) is a separate table in the GitHub issues.

CREATE TABLE github_identities (
    github_user_id  bigint      PRIMARY KEY,
    user_id         uuid        NOT NULL UNIQUE REFERENCES users (id) ON DELETE CASCADE,
    login           text        NOT NULL CHECK (login <> ''),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);
