-- #651 프로젝트 표시 이름(GitHub `owner/name`, #476 결정). projects 열로 두지 않는 이유:
-- 다른 조회가 projects 행 전체를 읽으므로 이름이 그 결과에 섞이지 않게 하고, 게시본이 없는
-- 프로젝트에도 보관 기한 시계가 필요하기 때문이다(analysis_publications에는 게시된 것만 있다).
CREATE TABLE project_display_names (
    project_id    uuid        PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    display_name  text        NOT NULL CHECK (length(display_name) BETWEEN 3 AND 201),
    -- 활성에서 차단된 시각(아래 trigger). 활성이면 NULL.
    blocked_since timestamptz,
    updated_at    timestamptz NOT NULL DEFAULT now()
);

-- analysis_publications_track_block과 같은 규칙이다(#101): 활성에서 차단되면 시작하고, 다시
-- 활성이 되면 지우며, 차단 상태끼리의 전이(정지 -> 연결 해제)는 그대로 둔다.
CREATE FUNCTION project_display_names_track_block() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.connection_state = 'active' THEN
        UPDATE project_display_names SET blocked_since = NULL
        WHERE project_id = NEW.id AND blocked_since IS NOT NULL;
    ELSIF OLD.connection_state = 'active' THEN
        UPDATE project_display_names SET blocked_since = now()
        WHERE project_id = NEW.id;
    END IF;
    RETURN NULL;
END $$;

CREATE TRIGGER project_display_names_track_block
    AFTER UPDATE OF connection_state ON projects
    FOR EACH ROW WHEN (OLD.connection_state IS DISTINCT FROM NEW.connection_state)
    EXECUTE FUNCTION project_display_names_track_block();
