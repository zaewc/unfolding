-- #428 게시 snapshot 저장(#114 합의, zaewc 2026-12-10). 게시가 끝난 snapshot만 행으로
-- 만들고 내용과 식별은 바꾸지 않는다. 행은 프로젝트 삭제 cascade나 차단 후 정리로만 지운다.
-- 실패 이력은 jobs에 남는다. "현재 게시" 포인터는 M2 소유인 projects를 바꾸지 않도록 별도
-- 테이블로 두고, 게시 트랜잭션에서만 바꾼다. 코드 발췌 원문은 두지 않는다.
-- 후보 테이블(analysis_candidates)은 저장 형식·안정 ID(#113) 합의 뒤 별도 migration으로 둔다.

CREATE TABLE analysis_snapshots (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    project_id       uuid        NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    target_sha       text        NOT NULL CHECK (target_sha ~ '^[0-9a-f]{40}$'),
    analyzer_version text        NOT NULL CHECK (length(analyzer_version) BETWEEN 1 AND 64),
    config_hash      text        NOT NULL CHECK (config_hash ~ '^[0-9a-f]{64}$'),
    generation       bigint      NOT NULL CHECK (generation > 0),
    -- 만든 job. jobs 행이 정리되어도 snapshot을 바꾸지 않도록 FK를 두지 않는다.
    job_id           uuid,
    created_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (project_id, target_sha, analyzer_version, config_hash),
    UNIQUE (id, project_id)
);

-- 단계별 결과. 단계를 더할 때마다 migration을 만들지 않도록 계약 버전과 함께 jsonb로 둔다.
CREATE TABLE analysis_snapshot_results (
    snapshot_id    uuid  NOT NULL REFERENCES analysis_snapshots(id) ON DELETE CASCADE,
    stage          text  NOT NULL CHECK (stage ~ '^[a-z][a-z0-9_]{0,63}$'),
    schema_version text  NOT NULL CHECK (length(schema_version) BETWEEN 1 AND 64),
    result         jsonb NOT NULL CHECK (octet_length(result::text) <= 1048576),
    PRIMARY KEY (snapshot_id, stage)
);

-- 프로젝트마다 현재 게시 snapshot 하나. snapshot은 같은 프로젝트의 것이어야 한다.
-- blocked_since: 활성에서 차단된 시각(아래 trigger). 차단 상태끼리의 전이
-- (정지 -> 연결 해제)로 projects.updated_at이 바뀌어도 보관 기한이 다시 시작되지 않게 한다.
CREATE TABLE analysis_publications (
    project_id    uuid        PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    snapshot_id   uuid        NOT NULL,
    published_at  timestamptz NOT NULL DEFAULT now(),
    blocked_since timestamptz,
    FOREIGN KEY (snapshot_id, project_id)
        REFERENCES analysis_snapshots(id, project_id) ON DELETE CASCADE
);

-- 보관 기한 시계(#101). 상태 전이와 같은 트랜잭션에서 바꾼다: 활성에서 차단되면(정지·연결
-- 해제·삭제 중·삭제됨) 시작하고, 다시 활성이 되면 지운다. 차단 상태끼리의 전이는 그대로 둔다.
-- projects 열은 바꾸지 않고 이 테이블만 쓴다.
CREATE FUNCTION analysis_publications_track_block() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.connection_state = 'active' THEN
        UPDATE analysis_publications SET blocked_since = NULL
        WHERE project_id = NEW.id AND blocked_since IS NOT NULL;
    ELSIF OLD.connection_state = 'active' THEN
        UPDATE analysis_publications SET blocked_since = now()
        WHERE project_id = NEW.id;
    END IF;
    RETURN NULL;
END $$;

CREATE TRIGGER analysis_publications_track_block
    AFTER UPDATE OF connection_state ON projects
    FOR EACH ROW WHEN (OLD.connection_state IS DISTINCT FROM NEW.connection_state)
    EXECUTE FUNCTION analysis_publications_track_block();
