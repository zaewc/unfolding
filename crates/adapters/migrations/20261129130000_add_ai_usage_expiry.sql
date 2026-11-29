-- #40: 이 시각까지 마감되지 않은 예약은 호출이 끝났다고 보고, 다음 예약 때
-- 환불 없이 `unconfirmed`로 마감한다. 이 컬럼 전에 남은 예약은 시작 1시간 뒤에 만료된다.
ALTER TABLE ai_usage ADD COLUMN expires_at timestamptz;

UPDATE ai_usage SET expires_at = started_at + interval '1 hour' WHERE state = 'reserved';
