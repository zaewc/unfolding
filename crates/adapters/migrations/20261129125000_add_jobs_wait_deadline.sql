-- #40: 한도 대기를 한 job의 마감 시각. 이 시각부터는 가져가지 않고 실패로 끝낸다.
-- 대기한 적 없는 job은 NULL이다.
ALTER TABLE jobs ADD COLUMN wait_deadline timestamptz;
