-- Existing project IDs have no trustworthy owner mapping. Stop for explicit repair.
DO $$ BEGIN
    IF EXISTS (SELECT 1 FROM jobs WHERE project_id IS NOT NULL) THEN
        RAISE EXCEPTION 'jobs.project_id requires explicit owner mapping before Project migration';
    END IF;
END $$;

ALTER TABLE github_integrations ADD UNIQUE (id, user_id);
CREATE TABLE projects (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    integration_id uuid NOT NULL,
    repository_id bigint NOT NULL CHECK (repository_id > 0),
    selected_branch text NOT NULL CHECK (length(btrim(selected_branch)) > 0),
    connection_state text NOT NULL DEFAULT 'active'
        CHECK (connection_state IN ('active', 'suspended', 'disconnected', 'deleting', 'deleted')),
    generation bigint NOT NULL DEFAULT 1 CHECK (generation > 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (owner_id, repository_id, selected_branch),
    UNIQUE (id, owner_id),
    FOREIGN KEY (integration_id, owner_id) REFERENCES github_integrations(id, user_id)
);

CREATE TABLE project_members (
    project_id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    role text NOT NULL DEFAULT 'owner' CHECK (role = 'owner'),
    FOREIGN KEY (project_id, user_id) REFERENCES projects(id, owner_id) ON DELETE CASCADE
);

ALTER TABLE jobs ADD CONSTRAINT jobs_project_id_fkey
    FOREIGN KEY (project_id) REFERENCES projects(id);
