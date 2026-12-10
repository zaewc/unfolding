-- #378: a finished deletion (`deleted` tombstone) no longer reserves the owner's
-- repository and branch, so the same selection can become a new Project.
ALTER TABLE projects DROP CONSTRAINT projects_owner_id_repository_id_selected_branch_key;
CREATE UNIQUE INDEX projects_live_owner_repository_branch
    ON projects (owner_id, repository_id, selected_branch)
    WHERE connection_state <> 'deleted';
