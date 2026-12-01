CREATE TABLE github_installation_events (
    delivery_id text PRIMARY KEY,
    provider text NOT NULL DEFAULT 'github' CHECK (provider = 'github'),
    app_id bigint NOT NULL CHECK (app_id > 0),
    environment text NOT NULL CHECK (environment IN ('development', 'production')),
    installation_id bigint NOT NULL CHECK (installation_id > 0),
    observation jsonb NOT NULL,
    FOREIGN KEY (provider, delivery_id) REFERENCES development_events(provider, delivery_id)
);

CREATE TABLE github_installation_denials (
    app_id bigint NOT NULL,
    environment text NOT NULL,
    installation_id bigint NOT NULL,
    repository_id bigint NOT NULL CHECK (repository_id >= 0),
    PRIMARY KEY (app_id, environment, installation_id, repository_id)
);
