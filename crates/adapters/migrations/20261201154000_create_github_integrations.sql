-- Synthetic metadata only until #31's retention/live-data questions are resolved.
CREATE TABLE github_installations (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    app_id bigint NOT NULL CHECK (app_id > 0),
    environment text NOT NULL CHECK (environment IN ('development', 'production')),
    installation_id bigint NOT NULL CHECK (installation_id > 0),
    account_id bigint NOT NULL CHECK (account_id > 0),
    account_type text NOT NULL CHECK (account_type IN ('User', 'Organization')),
    repository_selection text NOT NULL CHECK (repository_selection IN ('all', 'selected')),
    contents_read boolean NOT NULL,
    metadata_read boolean NOT NULL,
    status text NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'active', 'suspended', 'disconnected')),
    verified_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (app_id, environment, installation_id),
    CHECK (status <> 'active' OR
        (verified_at IS NOT NULL AND contents_read AND metadata_read))
);

CREATE TABLE github_integrations (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    installation_id uuid NOT NULL REFERENCES github_installations(id) ON DELETE CASCADE,
    github_user_id bigint NOT NULL CHECK (github_user_id > 0),
    status text NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'active', 'suspended', 'disconnected')),
    verified_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, installation_id),
    CHECK (status <> 'active' OR verified_at IS NOT NULL)
);
