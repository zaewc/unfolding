-- #379: 파일 요약 캐시를 Project에 묶어, Project 행이 지워지면(계정 삭제 cascade 포함)
-- 요약도 함께 지워지게 한다. 20261201150000의 "projects 테이블이 생기면 FK와 cascade를
-- 붙인다"를 이행한다.
-- 캐시이므로 기존 Project를 가리키지 않는 행(테스트·측정용 이름, 이미 지워진 Project)은
-- 버린다. 필요하면 다시 요약한다. 비교는 text로만 해서 잘못된 값이 cast 오류를 내지 않는다.
DELETE FROM file_summaries f
WHERE NOT EXISTS (SELECT 1 FROM projects p WHERE p.id::text = lower(f.project));

-- 빈 문자열 CHECK는 uuid 열에 쓸 수 없고 필요도 없다(NOT NULL과 FK가 대신한다).
ALTER TABLE file_summaries DROP CONSTRAINT file_summaries_project_check;
ALTER TABLE file_summaries ALTER COLUMN project TYPE uuid USING project::uuid;
ALTER TABLE file_summaries ADD CONSTRAINT file_summaries_project_fkey
    FOREIGN KEY (project) REFERENCES projects (id) ON DELETE CASCADE;
