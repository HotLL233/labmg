BEGIN;

ALTER TABLE sys_user ADD COLUMN IF NOT EXISTS labflow_user_id bigint;
ALTER TABLE sys_user ADD COLUMN IF NOT EXISTS employee_no varchar(64);
CREATE UNIQUE INDEX IF NOT EXISTS sys_user_labflow_uid_uniq
    ON sys_user (labflow_user_id)
    WHERE labflow_user_id IS NOT NULL AND del_flag = '0';

COMMIT;