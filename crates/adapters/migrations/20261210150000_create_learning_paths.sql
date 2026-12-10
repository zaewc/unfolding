-- #434 학습 경로와 레슨 진척 저장. 레슨 본문(#52)과 코드 발췌 원문은 두지 않는다.
--
-- 경로는 게시 snapshot 하나에서 만든 결과라 snapshot에 묶어 불변으로 둔다. snapshot이
-- 프로젝트 삭제 cascade나 차단 후 정리(analysis_snapshots::purge_blocked)로 지워지면 함께
-- 지워진다. path는 도메인 FeaturePath·TechnologyPath를 그대로 직렬화한 값이다(근거는
-- CodeReference 식별자·`경로:줄` 참조뿐이다).
CREATE TABLE learning_paths (
    snapshot_id uuid  NOT NULL,
    project_id  uuid  NOT NULL,
    kind        text  NOT NULL CHECK (kind IN ('feature', 'technology')),
    subject     text  NOT NULL CHECK (length(subject) BETWEEN 1 AND 128),
    path        jsonb NOT NULL CHECK (octet_length(path::text) <= 262144),
    PRIMARY KEY (snapshot_id, kind, subject),
    FOREIGN KEY (snapshot_id, project_id)
        REFERENCES analysis_snapshots(id, project_id) ON DELETE CASCADE
);

-- 사용자·프로젝트·개념(모듈) 키별 LessonProgress(#57). 진척은 경로가 아니라 개념에 붙어
-- 기능·기술 경로가 공유하고 snapshot이 바뀌어도 남는다. 사용자 데이터라 프로젝트(소유자)가
-- 지워지면 cascade로, 차단된 프로젝트는 learning_paths::purge_blocked로 지운다.
CREATE TABLE lesson_progress (
    project_id    uuid        NOT NULL,
    user_id       uuid        NOT NULL,
    concept       text        NOT NULL CHECK (length(concept) BETWEEN 1 AND 128),
    stage         text        NOT NULL
        CHECK (stage IN ('not_started', 'learning', 'practiced', 'verified')),
    version       text        CHECK (length(version) BETWEEN 1 AND 128),
    last_verified text        CHECK (length(last_verified) BETWEEN 1 AND 128),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, user_id, concept),
    FOREIGN KEY (project_id, user_id) REFERENCES projects(id, owner_id) ON DELETE CASCADE,
    -- 도메인 불변 조건: 시작 전에는 버전이 없고, Verified는 현재 버전을 검증한 상태다.
    CHECK ((stage = 'not_started') = (version IS NULL)),
    CHECK (version IS NOT NULL OR last_verified IS NULL),
    CHECK (stage <> 'verified' OR last_verified = version)
);
