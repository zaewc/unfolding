CREATE TABLE github_integration_verification_attempts (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    integration_id uuid NOT NULL REFERENCES github_integrations(id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL DEFAULT now() + interval '10 minutes'
);

CREATE INDEX github_integration_verification_attempts_integration_idx
    ON github_integration_verification_attempts (integration_id);
