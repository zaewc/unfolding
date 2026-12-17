-- 분석이 시작될 때의 프로젝트 코드 전송 동의 행(#558 3단계). 부여 사실의 증빙이며 권한이 아니다:
-- AI 호출은 호출 직전에 현재 동의를 다시 확인한다. 동의가 없었으면 NULL. job_id처럼 FK를 두지
-- 않는다(동의 행은 프로젝트와 함께 cascade로만 지워지고 snapshot도 같이 지워진다).

ALTER TABLE analysis_snapshots ADD COLUMN code_transfer_consent_seq bigint;
