BEGIN;
-- Freeze the department at creation; pre-upgrade orders can only use the creator's department as of upgrade.
ALTER TABLE lab_request ADD COLUMN collaborative_department_id bigint REFERENCES sys_dept(dept_id);
UPDATE lab_request r SET collaborative_department_id=u.dept_id FROM sys_user u JOIN sys_dept d ON d.dept_id=u.dept_id
 WHERE r.created_by=u.user_id AND r.collaborative_deadline IS NOT NULL;
ALTER TABLE lab_request ADD CONSTRAINT lab_request_department_requires_shared CHECK (collaborative_deadline IS NOT NULL OR collaborative_department_id IS NULL);
CREATE INDEX lab_request_collaborative_department ON lab_request(collaborative_department_id,id) WHERE collaborative_deadline IS NOT NULL;
COMMIT;
