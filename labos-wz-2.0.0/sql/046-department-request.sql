BEGIN;
-- 旧草稿继续保持个人语义，仅明确设置截止时间的申报单作为部门共同填报。
ALTER TABLE lab_request ADD COLUMN IF NOT EXISTS collaborative_deadline timestamptz;
CREATE INDEX IF NOT EXISTS lab_request_collaborative_drafts ON lab_request(created_by,collaborative_deadline) WHERE collaborative_deadline IS NOT NULL;
COMMIT;
